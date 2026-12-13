use std::{
    env,
    error::Error,
    fs::File,
    path::Path,
    process::{Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

fn run(mut command: Command, log: &str, limit: Duration) -> std::io::Result<Option<ExitStatus>> {
    let stdout = File::create(format!("{log}.stdout"))?;
    let stderr = File::create(format!("{log}.stderr"))?;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(stderr)
        .spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if start.elapsed() >= limit {
            match child.kill() {
                Ok(()) => {
                    child.wait()?;
                    return Ok(None);
                }
                Err(error) => return child.try_wait()?.map(Some).ok_or(error),
            }
        }
        thread::sleep(Duration::from_millis(5));
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let source = args.next().ok_or("usage: adapter PROGRAM.rs")?;
    if args.next().is_some() {
        return Err("usage: adapter PROGRAM.rs".into());
    }
    let binary = Path::new("./submission");
    let mut build = Command::new("rustc");
    // Match the upstream evaluator's compiler defaults for submitted test programs.
    build.arg(source).arg("-o").arg(binary);
    let result = match run(build, "compile", Duration::from_secs(15))? {
        None => "compile_timeout",
        Some(status) if !status.success() => "compile_error",
        Some(_) => match run(Command::new(binary), "execute", Duration::from_secs(5))? {
            None => "runtime_timeout",
            Some(status) if status.success() => "pass",
            Some(_) => "test_failure",
        },
    };
    println!("{result}");
    Ok(())
}
