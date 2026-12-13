use crate::policy::{ABSOLUTE, Gate, MIB, OPERATING_MIB, Outcome, Sample, emit};
use cudarc::driver::{CudaContext, CudaFunction, DriverError, result, sys};
use cudarc::nvrtc::{CompileOptions, Ptx, compile_ptx_with_opts};
use serde_json::json;
use std::ffi::CStr;
use std::path::Path;
use std::sync::Arc;

const WARM_BYTES: usize = 16 * MIB;
const CROSS_BYTES: usize = 8 * MIB;
const MIN_OPERATING_BYTES: usize = 3520 * MIB;
const OPERATING_IN_BUDGET: usize = 3552 * MIB;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Backend {
    Sync,
    Pool,
}

impl Backend {
    pub(crate) fn parse(name: &str) -> Outcome<Self> {
        match name {
            "sync" => Ok(Self::Sync),
            "pool" => Ok(Self::Pool),
            _ => Err("backend must be sync or pool".into()),
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Sync => "sync",
            Self::Pool => "pool",
        }
    }
}

struct Allocator {
    backend: Backend,
    stream: sys::CUstream,
    pool: Option<sys::CUmemoryPool>,
}

impl Allocator {
    fn alloc(&self, bytes: usize) -> Result<Buffer<'_>, DriverError> {
        // Stream and context are live. The buffer borrows this allocator.
        let ptr = unsafe {
            match self.backend {
                Backend::Sync => result::malloc_sync(bytes)?,
                Backend::Pool => result::malloc_async(self.stream, bytes)?,
            }
        };
        Ok(Buffer {
            ptr: Some(ptr),
            allocator: self,
        })
    }

    fn finish(&self) -> Outcome<()> {
        unsafe {
            result::stream::synchronize(self.stream)?;
            if let Some(pool) = self.pool {
                result::mem_pool::trim_to(pool, 0)?;
            }
            result::stream::synchronize(self.stream)?;
        }
        Ok(())
    }

    fn metrics(&self, phase: &str) -> Outcome<()> {
        let Some(pool) = self.pool else { return Ok(()) };
        let mut reserved = 0u64;
        let mut used = 0u64;
        unsafe {
            result::mem_pool::get_attribute(
                pool,
                sys::CUmemPool_attribute::CU_MEMPOOL_ATTR_RESERVED_MEM_CURRENT,
                (&mut reserved as *mut u64).cast(),
            )?;
            result::mem_pool::get_attribute(
                pool,
                sys::CUmemPool_attribute::CU_MEMPOOL_ATTR_USED_MEM_CURRENT,
                (&mut used as *mut u64).cast(),
            )?;
        }
        emit(
            json!({"event": "pool", "phase": phase, "reserved_bytes": reserved, "used_bytes": used}),
        );
        if phase == "trimmed" && (reserved != 0 || used != 0) {
            return Err("CUDA pool still holds device memory after cleanup".into());
        }
        Ok(())
    }
}

struct Buffer<'a> {
    ptr: Option<sys::CUdeviceptr>,
    allocator: &'a Allocator,
}

impl Buffer<'_> {
    fn address(&self) -> sys::CUdeviceptr {
        self.ptr.expect("live device allocation")
    }

    fn release(&mut self) -> Result<(), DriverError> {
        let Some(ptr) = self.ptr.take() else {
            return Ok(());
        };
        unsafe {
            match self.allocator.backend {
                Backend::Sync => result::free_sync(ptr),
                Backend::Pool => result::free_async(ptr, self.allocator.stream),
            }
        }
    }
}

impl Drop for Buffer<'_> {
    fn drop(&mut self) {
        if let Err(error) = self.release() {
            emit(json!({"event": "cleanup_error", "cuda_code": error.0 as u32}));
        }
    }
}

fn check_gpu(gate: &Gate) -> Outcome<()> {
    result::init()?;
    let device = result::device::get(0)?;
    let mut bdf = [0; 32];
    // Driver calls initialize only and query the device before retaining a context.
    unsafe { sys::cuDeviceGetPCIBusId(bdf.as_mut_ptr(), bdf.len() as i32, device).result()? };
    let bdf = unsafe { CStr::from_ptr(bdf.as_ptr()) }.to_str()?;
    let bdf = format!("{bdf:0>16}");
    let mut uuid = String::from("GPU-");
    for (index, byte) in result::device::get_uuid(device)?
        .bytes
        .into_iter()
        .enumerate()
    {
        if [4, 6, 8, 10].contains(&index) {
            uuid.push('-');
        }
        uuid.push_str(&format!("{:02x}", byte as u8));
    }
    if !uuid.eq_ignore_ascii_case(&gate.uuid) || !bdf.eq_ignore_ascii_case(&gate.bdf) {
        return Err(format!("CUDA device identity mismatch ({uuid}, {bdf})").into());
    }
    use sys::CUdevice_attribute::{
        CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MAJOR, CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MINOR,
    };
    let major = unsafe {
        result::device::get_attribute(device, CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MAJOR)?
    };
    let minor = unsafe {
        result::device::get_attribute(device, CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MINOR)?
    };
    if (major, minor) != (8, 6) {
        return Err("CUDA device is outside the sm_86 experiment scope".into());
    }
    emit(json!({"event": "cuda_identity", "uuid": uuid, "bdf": bdf, "compute_capability": "8.6"}));
    Ok(())
}

const RTC_SOURCE: &str = r#"extern "C" __global__ void rtc(unsigned char *buffer) {
    buffer[0] += 0x19;
}"#;

fn smoke(
    context: &Arc<CudaContext>,
    allocator: &Allocator,
    buffer: &Buffer<'_>,
    cubin: &Path,
) -> Outcome<(CudaFunction, CudaFunction)> {
    use cudarc::driver::{LaunchConfig, PushKernelArg};
    let stream = context.default_stream();
    let pointer = buffer.address();
    let aot = context
        .load_module(Ptx::from_file(cubin))?
        .load_function("aot")?;
    let ptx = compile_ptx_with_opts(
        RTC_SOURCE,
        CompileOptions {
            arch: Some("compute_86"),
            ..Default::default()
        },
    )?;
    let rtc = context.load_module(ptx)?.load_function("rtc")?;
    let one = LaunchConfig::for_num_elems(1);
    let mut readback = [0u8];
    // Both kernels take one pointer to the live warm buffer. The same stream
    // orders allocation and execution, and readback follows synchronization.
    unsafe {
        debug_assert_eq!(stream.cu_stream(), allocator.stream);
        stream.launch_builder(&aot).arg(&pointer).launch(one)?;
        stream.synchronize()?;
        result::memcpy_dtoh_sync(&mut readback, pointer)?;
        if readback != [0x43] {
            return Err("AOT kernel read-back mismatch".into());
        }
        emit(json!({"event": "kernel_smoke", "mode": "aot_sm86", "readback": readback[0]}));
        stream.launch_builder(&rtc).arg(&pointer).launch(one)?;
        stream.synchronize()?;
        result::memcpy_dtoh_sync(&mut readback, pointer)?;
        if readback != [0x5c] {
            return Err("NVRTC kernel read-back mismatch".into());
        }
        emit(json!({"event": "kernel_smoke", "mode": "nvrtc_compute86", "readback": readback[0]}));
    }
    Ok((aot, rtc))
}

fn commit_memory(allocator: &Allocator, buffer: &Buffer<'_>, bytes: usize) -> Outcome<()> {
    let address = buffer.address();
    let mut prefix = [0u8; 1];
    let mut suffix = [0u8; 1];
    // The allocation and fill use the same stream. The host copies occur after
    // the full allocation is touched and synchronized.
    unsafe {
        result::memset_d8_async(address, 0x5a, bytes, allocator.stream)?;
        result::stream::synchronize(allocator.stream)?;
        result::memcpy_dtoh_sync(&mut prefix, address)?;
        result::memcpy_dtoh_sync(&mut suffix, address + (bytes - 1) as u64)?;
    }
    if prefix != [0x5a] || suffix != [0x5a] {
        return Err("allocated memory failed synchronized endpoint read-back".into());
    }
    Ok(())
}

fn attempt<'a>(
    allocator: &'a Allocator,
    gate: &Gate,
    phase: &str,
    before: Sample,
    bytes: usize,
    expect_oom: bool,
) -> Outcome<Option<Buffer<'a>>> {
    if bytes == 0 || !gate.request_is_safe(before.observed_occupancy, bytes, before.free) {
        return Err("GPU request exceeds absolute bound or physical reserve".into());
    }
    let projected = before.charge + bytes;
    if expect_oom && !(gate.hard() + MIB..=gate.hard() + CROSS_BYTES).contains(&projected) {
        return Err("crossing is outside the intended 1–8 MiB over-limit window".into());
    }
    if !expect_oom && projected + 16 * MIB > gate.hard() {
        return Err("in-budget case has insufficient margin for allocator rounding".into());
    }
    emit(
        json!({"event": "allocation_plan", "phase": phase, "backend": allocator.backend.name(),
        "request_bytes": bytes, "charge_before_bytes": before.charge, "physical_free_before_bytes": before.free,
        "expected": if expect_oom { "oom" } else { "success" }}),
    );
    let buffer = match allocator.alloc(bytes) {
        Ok(buffer) => {
            emit(
                json!({"event": "allocation_result", "phase": phase, "result": "success", "cuda_code": 0}),
            );
            if expect_oom {
                return Err("allocation that should have crossed hard limit succeeded".into());
            }
            commit_memory(allocator, &buffer, bytes)?;
            emit(
                json!({"event": "allocation_commit", "phase": phase, "bytes": bytes,
                "prefix_readback": 0x5a, "suffix_readback": 0x5a}),
            );
            Some(buffer)
        }
        Err(error) => {
            let code = error.0 as u32;
            emit(json!({"event": "allocation_result", "phase": phase,
                "result": if code == 2 { "oom" } else { "cuda_error" }, "cuda_code": code}));
            if !expect_oom || error.0 != sys::CUresult::CUDA_ERROR_OUT_OF_MEMORY {
                return Err(format!("unexpected result at {phase}: {error:?}").into());
            }
            None
        }
    };
    let after = gate.sample(&format!("{phase}_after"))?;
    allocator.metrics(&format!("{phase}_after"))?;
    if !before.same_host_oom(after) {
        return Err("host OOM counter changed during allocation".into());
    }
    // A failed asynchronous request can leave backing cached until the pool is trimmed.
    // The matrix verifier checks both backing and live bytes before and after the refusal.
    if expect_oom && allocator.backend == Backend::Sync && after.charge != before.charge {
        return Err("charge changed after refused allocation".into());
    }
    if !expect_oom {
        let growth = after
            .charge
            .checked_sub(before.charge)
            .ok_or("allocation charge shrank")?;
        if growth < bytes || growth > bytes + 16 * MIB {
            return Err("GPU charge does not corroborate the successful allocation".into());
        }
    }
    Ok(buffer)
}

fn warmed(
    context: &Arc<CudaContext>,
    allocator: &Allocator,
    gate: &Gate,
    cubin: &Path,
    matched: Option<usize>,
) -> Outcome<()> {
    let context_sample = gate.sample("context")?;
    let mut warm = attempt(allocator, gate, "warm", context_sample, WARM_BYTES, false)?
        .ok_or("warm allocation missing")?;
    let _kernels = smoke(context, allocator, &warm, cubin)?;
    allocator.metrics("warmed")?;
    let warmed = gate.sample("warmed")?;
    if gate.hard_mib == OPERATING_MIB {
        let bulk_bytes = OPERATING_IN_BUDGET
            .checked_sub(warmed.charge)
            .ok_or("context too large")?;
        let mut bulk = attempt(allocator, gate, "operating", warmed, bulk_bytes, false)?
            .ok_or("operating allocation missing")?;
        let ready = gate.sample("operating_held")?;
        if ready.charge < MIN_OPERATING_BYTES {
            return Err("operating case did not reach meaningful utilization".into());
        }
        let crossing = (gate.hard() + CROSS_BYTES)
            .checked_sub(ready.charge)
            .ok_or("invalid charge")?;
        attempt(allocator, gate, "contrast", ready, crossing, true)?;
        bulk.release()?;
    } else {
        let bytes = if gate.hard_mib == 768 {
            matched.ok_or("768 MiB trial requires the 512 MiB request byte count")?
        } else {
            (gate.hard() + CROSS_BYTES)
                .checked_sub(warmed.charge)
                .ok_or("invalid charge")?
        };
        if bytes < 128 * MIB {
            return Err("contrast allocation too small for the rehearsed workload".into());
        }
        if let Some(mut contrast) = attempt(
            allocator,
            gate,
            "contrast",
            warmed,
            bytes,
            gate.hard_mib == 512,
        )? {
            contrast.release()?;
        }
    }
    warm.release()?;
    Ok(())
}

pub(crate) fn run(
    gate: &Gate,
    backend: Backend,
    cubin: &Path,
    matched: Option<usize>,
) -> Outcome<()> {
    let baseline = gate.sample("before_cuda")?;
    if baseline.charge != 0
        || baseline.peak.bytes != 0
        || !gate.request_is_safe(0, OPERATING_MIB * MIB + CROSS_BYTES, baseline.free)
    {
        return Err("GPU leaf must be idle with physical headroom for the full rehearsal".into());
    }
    check_gpu(gate)?;
    let context = CudaContext::new(0)?;
    let stream = context.default_stream();
    let pool = if backend == Backend::Pool {
        let device = context.cu_device();
        let pool = unsafe { result::device::get_mem_pool(device)? };
        // Keep backing storage for the lifetime of the measured workload, and
        // trim explicitly to measure release of the allocator cache.
        let mut retain_bytes = ABSOLUTE as u64;
        unsafe {
            result::mem_pool::set_attribute(
                pool,
                sys::CUmemPool_attribute::CU_MEMPOOL_ATTR_RELEASE_THRESHOLD,
                (&mut retain_bytes as *mut u64).cast(),
            )?;
        }
        Some(pool)
    } else {
        None
    };
    let allocator = Allocator {
        backend,
        stream: stream.cu_stream(),
        pool,
    };
    let outcome = warmed(&context, &allocator, gate, cubin, matched);
    let cleanup = allocator
        .finish()
        .and_then(|()| allocator.metrics("trimmed"))
        .and_then(|()| gate.sample("context_only"));
    drop(stream);
    drop(context);
    let after = gate.sample("after_context");
    let context_only = cleanup?;
    let after = after?;
    if after.charge != baseline.charge
        || !baseline.same_host_oom(after)
        || !baseline.same_host_oom(context_only)
    {
        return Err("GPU charges failed to recover or host OOM counters changed".into());
    }
    emit(
        json!({"event": "cleanup", "initial_bytes": baseline.charge, "final_bytes": after.charge,
        "peak_bytes": after.peak.bytes, "peak_source": after.peak.source()}),
    );
    outcome
}
