use crate::wal::{WalError, WalStorage};
use green_reconciler::NodeIndex;
use green_reconciler::engine::{
    DomainCommand, DomainEvent, Generation, MonoTime, ReconcilerCore, Routed,
};
use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::{Instant as TokioInstant, sleep_until};
use tokio_util::sync::CancellationToken;

/// Asynchronous provider adapter executing fenced commands dispatched by Tier 3.
pub trait ProviderExecutor: Send + Sync + 'static {
    fn execute(
        &self,
        cmd: DomainCommand,
        cancel: CancellationToken,
    ) -> impl Future<Output = Option<DomainEvent>> + Send;
}

/// Summary produced when the Tier 3 runtime loop reaches quiescence.
pub struct RuntimeReport {
    pub core: ReconcilerCore,
    pub steps: usize,
    pub wal_batches_committed: usize,
    pub wal_records_committed: usize,
    pub commands_dispatched: usize,
    pub cancellations_sent: usize,
}

/// Runs the Tier 3 Group-Commit Tokio loop until `core` reaches quiescence.
pub async fn run_runtime<W: WalStorage, P: ProviderExecutor>(
    core: ReconcilerCore,
    wal: W,
    provider: Arc<P>,
) -> Result<RuntimeReport, WalError> {
    run_runtime_with_events(core, wal, provider, None).await
}

/// Same as [`run_runtime`], plus an optional external event stream (e.g., drift probes).
pub async fn run_runtime_with_events<W: WalStorage, P: ProviderExecutor>(
    mut core: ReconcilerCore,
    mut wal: W,
    provider: Arc<P>,
    mut external_rx: Option<mpsc::UnboundedReceiver<Routed<DomainEvent>>>,
) -> Result<RuntimeReport, WalError> {
    let boot_instant = TokioInstant::now();
    let (tx, mut rx) = mpsc::unbounded_channel::<Routed<DomainEvent>>();
    let mut active_tokens: HashMap<NodeIndex, (Generation, CancellationToken)> = HashMap::new();
    let mut pending_events: Vec<Routed<DomainEvent>> = Vec::new();

    let mut steps = 0usize;
    let mut wal_batches_committed = 0usize;
    let mut wal_records_committed = 0usize;
    let mut commands_dispatched = 0usize;
    let mut cancellations_sent = 0usize;

    loop {
        while let Ok(ev) = rx.try_recv() {
            pending_events.push(ev);
        }
        if let Some(ext) = external_rx.as_mut() {
            while let Ok(ev) = ext.try_recv() {
                pending_events.push(ev);
            }
        }

        let elapsed_ms = boot_instant.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
        let step = core.step_batch(std::mem::take(&mut pending_events), MonoTime(elapsed_ms));
        steps += 1;

        if !step.wal_deltas.is_empty() {
            wal.commit_batch(&step.wal_deltas).await?;
            wal_batches_committed += 1;
            wal_records_committed += step.wal_deltas.len();
        }

        for routed_cmd in step.commands {
            let node = routed_cmd.node;
            let generation = routed_cmd.generation;

            match routed_cmd.payload {
                DomainCommand::CancelInFlight => {
                    if let Some((active_gen, token)) = active_tokens.get(&node)
                        && *active_gen == generation
                    {
                        token.cancel();
                        active_tokens.remove(&node);
                        cancellations_sent += 1;
                    }
                }
                cmd => {
                    let cancel = CancellationToken::new();
                    active_tokens.insert(node, (generation, cancel.clone()));
                    commands_dispatched += 1;

                    let tx_clone = tx.clone();
                    let provider_clone = Arc::clone(&provider);

                    tokio::spawn(async move {
                        if let Some(event) = provider_clone.execute(cmd, cancel).await {
                            let _ = tx_clone.send(Routed {
                                node,
                                generation,
                                payload: event,
                            });
                        }
                    });
                }
            }
        }

        if core.is_quiescent() {
            break;
        }

        match step.next_wakeup {
            Some(wakeup) => {
                let deadline = boot_instant + Duration::from_millis(wakeup.0);
                tokio::select! {
                    maybe_ev = rx.recv() => match maybe_ev {
                        Some(ev) => pending_events.push(ev),
                        None => break,
                    },
                    maybe_ext = recv_optional(&mut external_rx), if external_rx.is_some() => match maybe_ext {
                        Some(ev) => pending_events.push(ev),
                        None => { external_rx = None; }
                    },
                    _ = sleep_until(deadline) => {}
                }
            }
            None => tokio::select! {
                maybe_ev = rx.recv() => match maybe_ev {
                    Some(ev) => pending_events.push(ev),
                    None => break,
                },
                maybe_ext = recv_optional(&mut external_rx), if external_rx.is_some() => match maybe_ext {
                    Some(ev) => pending_events.push(ev),
                    None => { external_rx = None; }
                },
            },
        }
    }

    Ok(RuntimeReport {
        core,
        steps,
        wal_batches_committed,
        wal_records_committed,
        commands_dispatched,
        cancellations_sent,
    })
}

async fn recv_optional(
    rx: &mut Option<mpsc::UnboundedReceiver<Routed<DomainEvent>>>,
) -> Option<Routed<DomainEvent>> {
    match rx.as_mut() {
        Some(inner) => inner.recv().await,
        None => std::future::pending().await,
    }
}
