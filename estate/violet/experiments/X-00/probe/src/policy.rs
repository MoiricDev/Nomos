use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub(crate) const MIB: usize = 1 << 20;
pub(crate) const ABSOLUTE: usize = 4_000_000_000;
pub(crate) const OPERATING_MIB: usize = 3584;
const CGROOT: &str = "/sys/fs/cgroup";
const OVERHEAD: usize = 16 * MIB;
const PHYSICAL_RESERVE: usize = 2048 * MIB;
const X50_PHYSICAL_RESERVE: usize = (4800 - OPERATING_MIB - 8) * MIB - OVERHEAD;
const MAX_CAPACITY_DIFFERENCE: usize = 256 * MIB;

pub(crate) type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

pub(crate) fn emit(value: Value) {
    println!("{value}");
}

fn unified(contents: &str) -> Outcome<PathBuf> {
    let found: Vec<_> = contents
        .lines()
        .filter_map(|line| line.strip_prefix("0::/"))
        .collect();
    let [path] = found.as_slice() else {
        return Err("ambiguous unified cgroup".into());
    };
    if !path.is_empty()
        && path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err("invalid cgroup path".into());
    }
    Ok(Path::new(CGROOT).join(path))
}

fn member(pid: u32) -> Outcome<PathBuf> {
    unified(&fs::read_to_string(format!("/proc/{pid}/cgroup"))?)
}

pub(crate) fn resource_value<'a>(contents: &'a str, key: &str) -> Outcome<&'a str> {
    let mut matches = contents.lines().filter_map(|line| {
        let mut fields = line.split_whitespace();
        (fields.next()? == key).then_some(fields)
    });
    let mut fields = matches.next().ok_or("GPU resource missing from dmem")?;
    let value = fields.next().ok_or("missing dmem value")?;
    if fields.next().is_some() || matches.next().is_some() {
        return Err("ambiguous dmem record".into());
    }
    Ok(value)
}

fn read_resource(group: &Path, filename: &str, key: &str) -> Outcome<String> {
    Ok(resource_value(&fs::read_to_string(group.join(filename))?, key)?.to_owned())
}

fn parse_number(number: &str) -> Outcome<usize> {
    if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("expected numeric byte count".into());
    }
    Ok(number.parse()?)
}

fn uid() -> u32 {
    // getuid needs no resources and has no failure mode.
    unsafe { libc::getuid() }
}

fn require_leaf(group: &Path, uid: u32) -> Outcome<()> {
    let suffix = format!("user@{uid}.service/violet.slice/violet-research.service");
    if group.ends_with(suffix) {
        Ok(())
    } else {
        Err("probe is outside the expected Violet user-service leaf".into())
    }
}

fn verify_processes(group: &Path, expected_pid: u32) -> Outcome<()> {
    // getppid reads the current probe process's real parent from the kernel.
    let supervisor = unsafe { libc::getppid() } as u32;
    if supervisor <= 1 || member(supervisor)? != group {
        return Err("probe must be launched by the Violet supervisor in the leaf".into());
    }
    let procs = fs::read_to_string(group.join("cgroup.procs"))?;
    let mut observed = procs
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<Vec<u32>, _>>()?;
    observed.sort_unstable();
    observed.dedup();
    let expected = [supervisor.min(expected_pid), supervisor.max(expected_pid)];
    if observed != expected {
        return Err("Violet leaf contains an unexpected process".into());
    }
    if fs::read_dir(group)?
        .any(|entry| entry.is_err() || entry.is_ok_and(|item| item.path().is_dir()))
    {
        return Err("Violet leaf has a descendant or unreadable entry".into());
    }
    Ok(())
}

fn request_is_safe(charge: usize, request: usize, free: usize, reserve: usize) -> bool {
    let Some(rounded) = request.checked_add(OVERHEAD) else {
        return false;
    };
    charge
        .checked_add(rounded)
        .is_some_and(|peak| peak <= ABSOLUTE)
        && rounded
            .checked_add(reserve)
            .is_some_and(|needed| free >= needed)
}

pub(crate) struct Gate {
    pub(crate) hard_mib: usize,
    pub(crate) profile: Option<&'static str>,
    physical_reserve: usize,
    pub(crate) uuid: String,
    pub(crate) bdf: String,
    pub(crate) group: PathBuf,
    socket: PathBuf,
    key: String,
    capacity: usize,
    initial_free: std::cell::OnceCell<usize>,
    last_peak: std::cell::Cell<Option<Peak>>,
}

#[derive(Clone, Copy)]
pub(crate) struct Sample {
    pub(crate) charge: usize,
    pub(crate) free: usize,
    pub(crate) peak: Peak,
    pub(crate) observed_occupancy: usize,
    host_oom: [usize; 2],
}

#[derive(Clone, Copy)]
pub(crate) struct Peak {
    pub(crate) bytes: usize,
    kernel_counter: bool,
}

impl Peak {
    pub(crate) fn source(self) -> &'static str {
        if self.kernel_counter {
            "dmem.peak"
        } else {
            "sampled_dmem.current"
        }
    }
}

fn observed_peak(
    current: usize,
    kernel_peak: Option<usize>,
    previous: Option<Peak>,
) -> Outcome<Peak> {
    let previous_bytes = previous.map_or(0, |peak| peak.bytes);
    let kernel_counter = kernel_peak.is_some();
    if previous.is_some_and(|peak| peak.kernel_counter != kernel_counter) {
        return Err("GPU peak source changed during the trial".into());
    }
    let bytes = kernel_peak.unwrap_or_else(|| current.max(previous_bytes));
    if bytes < current || bytes < previous_bytes {
        return Err("GPU peak inconsistent with current or previous readback".into());
    }
    Ok(Peak {
        bytes,
        kernel_counter,
    })
}

impl Sample {
    pub(crate) fn same_host_oom(&self, other: Self) -> bool {
        self.host_oom == other.host_oom
    }
}

impl Gate {
    pub(crate) fn from_env() -> Outcome<Self> {
        let hard_mib = parse_number(&std::env::var("VIOLET_GPU_HARD_MIB")?)?;
        let (profile, physical_reserve) = match std::env::var("VIOLET_X00_PROFILE").as_deref() {
            Err(std::env::VarError::NotPresent) => (None, PHYSICAL_RESERVE),
            Ok("x50-inference") => (Some("x50-inference"), X50_PHYSICAL_RESERVE),
            _ => return Err("unknown X-00 qualification profile".into()),
        };
        let uuid = std::env::var("VIOLET_GPU_UUID")?;
        let bdf = std::env::var("VIOLET_GPU_BDF")?.to_ascii_lowercase();
        let socket =
            PathBuf::from(std::env::var_os("VIOLET_GPU_OBSERVER").ok_or("missing observer")?);
        let uuid_tail = uuid.strip_prefix("GPU-").ok_or("invalid GPU UUID")?;
        if !matches!(hard_mib, 512 | 768 | OPERATING_MIB)
            || std::env::var("CUDA_VISIBLE_DEVICES")? != uuid
            || !valid_hex_layout(uuid_tail, b"xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx")
            || !valid_hex_layout(&bdf, b"xxxxxxxx:xx:xx.x")
            || !socket.is_absolute()
        {
            return Err("invalid GPU identity, observer path, or hard limit".into());
        }
        let group = member(std::process::id())?;
        require_leaf(&group, uid())?;
        let key = format!("nvidia/{bdf}/vidmem");
        let capacity = parse_number(&read_resource(Path::new(CGROOT), "dmem.capacity", &key)?)?;
        Ok(Self {
            hard_mib,
            profile,
            physical_reserve,
            uuid,
            bdf,
            group,
            socket,
            key,
            capacity,
            initial_free: std::cell::OnceCell::new(),
            last_peak: std::cell::Cell::new(None),
        })
    }

    pub(crate) fn request_is_safe(&self, charge: usize, request: usize, free: usize) -> bool {
        request_is_safe(charge, request, free, self.physical_reserve)
    }

    pub(crate) fn hard(&self) -> usize {
        self.hard_mib * MIB
    }

    fn physical(&self) -> Outcome<(usize, usize, String, String, i32, u64)> {
        let stream = UnixStream::connect(&self.socket)?;
        stream.set_read_timeout(Some(Duration::from_secs(7)))?;
        let cred = peer_credentials(&stream)?;
        if cred.uid != uid() || cred.pid <= 0 {
            return Err("observer peer credentials do not match launcher user".into());
        }
        let observer_group = member(cred.pid as u32)?;
        if observer_group.starts_with(&self.group) {
            return Err("physical observer shares the capped worker cgroup".into());
        }
        self.uncapped_ancestors(&observer_group)?;
        let mut line = String::new();
        BufReader::new(stream.take(1024)).read_line(&mut line)?;
        let fields: Vec<_> = line.trim_end_matches('\n').split(',').collect();
        let [uuid, bdf, driver, free_mib, total_mib, sample_time, group] = fields.as_slice() else {
            return Err("malformed observer sample".into());
        };
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        let sample_time = parse_number(sample_time)? as u64;
        let free = parse_number(free_mib)?
            .checked_mul(MIB)
            .ok_or("invalid physical free")?;
        let total = parse_number(total_mib)?
            .checked_mul(MIB)
            .ok_or("invalid physical total")?;
        if *uuid != self.uuid
            || !bdf.eq_ignore_ascii_case(&self.bdf)
            || *driver == ""
            || unified(&format!("0::{group}"))? != observer_group
            || !line.ends_with('\n')
            || !matches!(now.checked_sub(sample_time), Some(0..=5))
            || free > total
            || total.abs_diff(self.capacity) > MAX_CAPACITY_DIFFERENCE
        {
            return Err(
                "physical observer sample is stale, unscoped identity unproven, or inconsistent"
                    .into(),
            );
        }
        Ok((
            free,
            total,
            driver.to_string(),
            group.to_string(),
            cred.pid,
            sample_time,
        ))
    }

    fn uncapped_ancestors(&self, start: &Path) -> Outcome<()> {
        for group in start
            .ancestors()
            .take_while(|path| *path != Path::new(CGROOT))
        {
            match fs::read_to_string(group.join("dmem.max")) {
                Ok(contents) if resource_value(&contents, &self.key)? != "max" => {
                    return Err(format!("confounding GPU limit in {}", group.display()).into());
                }
                Ok(_) => (),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }

    pub(crate) fn sample(&self, phase: &str) -> Outcome<Sample> {
        verify_processes(&self.group, std::process::id())?;
        self.uncapped_ancestors(self.group.parent().ok_or("worker cgroup has no parent")?)?;
        let (free, total, driver, observer_group, observer_pid, sample_time) = self.physical()?;
        let hard = parse_number(&read_resource(&self.group, "dmem.max", &self.key)?)?;
        let soft = parse_number(&read_resource(&self.group, "dmem.min", &self.key)?)?;
        let charge = parse_number(&read_resource(&self.group, "dmem.current", &self.key)?)?;
        let kernel_peak = match fs::read_to_string(self.group.join("dmem.peak")) {
            Ok(contents) => Some(parse_number(resource_value(&contents, &self.key)?)?),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        let peak = observed_peak(charge, kernel_peak, self.last_peak.get())?;
        self.last_peak.set(Some(peak));
        let ram = |name: &str| -> Outcome<usize> {
            parse_number(fs::read_to_string(self.group.join(name))?.trim())
        };
        let host_max = ram("memory.max")?;
        let host_swap_max = ram("memory.swap.max")?;
        let host_current = ram("memory.current")?;
        let host_peak = ram("memory.peak")?;
        let host_events = fs::read_to_string(self.group.join("memory.events"))?;
        let host_oom = [
            parse_number(resource_value(&host_events, "oom")?)?,
            parse_number(resource_value(&host_events, "oom_kill")?)?,
        ];
        let initial_free = *self.initial_free.get_or_init(|| free);
        let observed_occupancy = charge.max(initial_free.saturating_sub(free));
        emit(
            json!({"event": "sample", "phase": phase, "cgroup": self.group,
            "uuid": self.uuid, "bdf": self.bdf, "driver": driver, "resource": self.key,
            "hard_bytes": hard, "soft_bytes": soft, "charge_bytes": charge, "peak_bytes": peak.bytes, "peak_source": peak.source(),
            "physical_capacity_bytes": self.capacity, "physical_free_bytes": free,
            "physical_total_bytes": total, "observed_occupancy_bytes": observed_occupancy, "observer_pid": observer_pid,
            "observer_cgroup": observer_group, "observer_sample_time": sample_time,
            "host_max_bytes": host_max, "host_swap_max_bytes": host_swap_max,
            "host_current_bytes": host_current, "host_peak_bytes": host_peak, "host_oom": host_oom}),
        );
        if hard != self.hard() || soft != 0 || charge > hard || peak.bytes > hard {
            return Err("GPU quota or accounting readback failed".into());
        }
        if observed_occupancy > ABSOLUTE || free < self.physical_reserve {
            return Err("physical GPU occupancy or desktop reserve failed".into());
        }
        if host_max == 0
            || host_max > 16_000_000_000
            || host_swap_max != 0
            || !host_max
                .checked_sub(host_current)
                .is_some_and(|headroom| headroom >= 512 * MIB)
        {
            return Err("host policy readback or RAM headroom failed".into());
        }
        Ok(Sample {
            charge,
            free,
            peak,
            observed_occupancy,
            host_oom,
        })
    }
}

fn valid_hex_layout(value: &str, pattern: &[u8]) -> bool {
    value.len() == pattern.len()
        && value.bytes().zip(pattern).all(|(actual, expected)| {
            if *expected == b'x' {
                actual.is_ascii_hexdigit()
            } else {
                actual == *expected
            }
        })
}

fn peer_credentials(stream: &UnixStream) -> Outcome<libc::ucred> {
    let mut cred = std::mem::MaybeUninit::<libc::ucred>::uninit();
    let mut len = size_of::<libc::ucred>() as libc::socklen_t;
    // The kernel writes a ucred into the buffer on success. Verify the returned size.
    let status = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            cred.as_mut_ptr().cast(),
            &mut len,
        )
    };
    if status != 0 || len as usize != size_of::<libc::ucred>() {
        return Err("could not authenticate observer process".into());
    }
    Ok(unsafe { cred.assume_init() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resource_is_exact_numeric_and_unique() {
        let resource = "nvidia/00000000:01:00.0/vidmem";
        assert!(resource_value("Not Supported", resource).is_err());
        assert!(resource_value(&format!("{resource} 0\n{resource} 0"), resource).is_err());
        assert!(resource_value(&format!("{resource} 0 stale"), resource).is_err());
        assert!(resource_value(&format!("{resource}0 0"), resource).is_err());
        assert!(
            parse_number(resource_value(&format!("{resource} max"), resource).unwrap()).is_err()
        );
        assert_eq!(
            resource_value(&format!("other 3\n{resource} 512"), resource).unwrap(),
            "512"
        );
    }

    #[test]
    fn leaf_must_be_the_correct_user_and_service_boundary() {
        let leaf = unified(
            "0::/user.slice/user-1000.slice/user@1000.service/violet.slice/violet-research.service",
        )
        .unwrap();
        assert!(require_leaf(&leaf, 1000).is_ok());
        assert!(require_leaf(&leaf, 1001).is_err());
        assert!(require_leaf(&leaf.join("child.scope"), 1000).is_err());
        assert!(unified("0::/a/../b").is_err());
        assert!(unified("0::/a\n0::/b").is_err());
    }

    #[test]
    fn records_sampled_and_kernel_peaks_without_mixing_sources() {
        let first = observed_peak(12, None, None).unwrap();
        let lower = observed_peak(4, None, Some(first)).unwrap();
        assert_eq!(lower.source(), "sampled_dmem.current");
        assert_eq!(lower.bytes, 12);
        let higher = observed_peak(14, None, Some(lower)).unwrap();
        assert_eq!(higher.bytes, 14);
        assert!(observed_peak(4, Some(20), Some(lower)).is_err());

        let kernel = observed_peak(12, Some(16), None).unwrap();
        assert_eq!(kernel.source(), "dmem.peak");
        assert_eq!(kernel.bytes, 16);
        assert!(observed_peak(12, Some(15), Some(kernel)).is_err());
        assert!(observed_peak(18, Some(17), Some(kernel)).is_err());
        assert!(observed_peak(12, None, Some(kernel)).is_err());
    }

    #[test]
    fn bounds_include_overhead_and_desktop_reserve() {
        assert!(request_is_safe(
            3584 * MIB,
            8 * MIB,
            3 * 1024 * MIB,
            PHYSICAL_RESERVE
        ));
        assert!(!request_is_safe(
            3584 * MIB,
            9 * MIB,
            PHYSICAL_RESERVE + 8 * MIB,
            PHYSICAL_RESERVE
        ));
        let crossing = (OPERATING_MIB + 8) * MIB;
        assert!(request_is_safe(
            0,
            crossing,
            4800 * MIB,
            X50_PHYSICAL_RESERVE
        ));
        assert!(!request_is_safe(
            0,
            crossing,
            4800 * MIB - 1,
            X50_PHYSICAL_RESERVE
        ));
        assert!(!request_is_safe(ABSOLUTE, 1, usize::MAX, PHYSICAL_RESERVE));
        assert!(!request_is_safe(
            0,
            usize::MAX,
            usize::MAX,
            PHYSICAL_RESERVE
        ));
    }
}
