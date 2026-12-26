//! Memory and CPUs available to this process, from cgroup v1/v2 limits and the Linux host.

use std::fs::read_to_string;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Resources {
    /// Usable memory in bytes
    pub memory: u64,
    /// Usable CPUs, rounded up like the JVM does: 1500m is 2 CPUs
    pub cpus: u64,
    /// Whether the memory comes from a cgroup limit rather than from the whole machine
    pub memory_limited: bool,
}

/// `None` when the resources are unknown, such as on macOS and Windows.
pub fn detect() -> Option<Resources> {
    detect_from(Path::new("/"))
}

fn detect_from(root: &Path) -> Option<Resources> {
    let host_memory = host_memory(&root.join("proc/meminfo"))?;
    let host_cpus = allowed_cpus(&root.join("proc/self/status")).unwrap_or_else(|| {
        std::thread::available_parallelism().map_or(1, |cpus| cpus.get() as u64)
    });
    let limits = cgroup_limits(root);
    let memory = limits.memory.unwrap_or(u64::MAX).min(host_memory);
    Some(Resources {
        memory,
        cpus: limits.cpus.unwrap_or(u64::MAX).min(host_cpus).max(1),
        // cgroup v1 reports a huge number when there is no limit
        memory_limited: memory < host_memory,
    })
}

/// `MemTotal:       16384 kB`
fn host_memory(meminfo: &Path) -> Option<u64> {
    let content = read_to_string(meminfo).ok()?;
    let total = content.lines().find_map(|l| l.strip_prefix("MemTotal:"))?;
    let kb: u64 = total.split_whitespace().next()?.parse().ok()?;
    (kb > 0).then_some(kb * 1024)
}

/// CPU affinity, which includes the cpuset: `Cpus_allowed_list: 0-3,8`
fn allowed_cpus(status: &Path) -> Option<u64> {
    let content = read_to_string(status).ok()?;
    let list = content
        .lines()
        .find_map(|l| l.strip_prefix("Cpus_allowed_list:"))?;
    let mut count = 0;
    for range in list.trim().split(',') {
        let (first, last) = range.split_once('-').unwrap_or((range, range));
        let (first, last): (u64, u64) = (first.parse().ok()?, last.parse().ok()?);
        count += last.checked_sub(first)? + 1;
    }
    Some(count)
}

#[derive(Default)]
struct Limits {
    memory: Option<u64>,
    cpus: Option<u64>,
}

impl Limits {
    fn add_memory(&mut self, limit: Option<u64>) {
        let limit = limit.filter(|limit| *limit > 0);
        self.memory = self.memory.into_iter().chain(limit).min();
    }

    fn add_cpus(&mut self, quota: Option<u64>, period: Option<u64>) {
        if let (Some(quota), Some(period)) = (quota, period)
            && quota > 0
            && period > 0
        {
            self.cpus = self.cpus.into_iter().chain([quota.div_ceil(period)]).min();
        }
    }
}

/// The tightest limits of the cgroup of this process and of all its ancestors.
fn cgroup_limits(root: &Path) -> Limits {
    let mut limits = Limits::default();
    let mount = root.join("sys/fs/cgroup");
    // lines are `hierarchy-id:controllers:path`, without controllers for cgroup v2
    let cgroups = read_to_string(root.join("proc/self/cgroup")).unwrap_or_default();
    for line in cgroups.lines() {
        let mut fields = line.splitn(3, ':').skip(1);
        let (Some(controllers), Some(path)) = (fields.next(), fields.next()) else {
            continue;
        };
        if controllers.is_empty() {
            for dir in cgroup_dirs(&mount, path) {
                limits.add_memory(read_number(&dir.join("memory.max")));
                // `max 100000` or `150000 100000`
                let cpu_max = read_to_string(dir.join("cpu.max")).unwrap_or_default();
                let mut cpu_max = cpu_max.split_whitespace().map(|v| v.parse().ok());
                limits.add_cpus(cpu_max.next().flatten(), cpu_max.next().flatten());
            }
            continue;
        }
        for controller in controllers.split(',') {
            // the hierarchy is mounted as `cpu,cpuacct`, usually with a `cpu` symlink
            let mount = [controller, controllers]
                .map(|name| mount.join(name))
                .into_iter()
                .find(|dir| dir.is_dir());
            let Some(mount) = mount else { continue };
            for dir in cgroup_dirs(&mount, path) {
                match controller {
                    "memory" => limits.add_memory(read_number(&dir.join("memory.limit_in_bytes"))),
                    "cpu" => limits.add_cpus(
                        read_number(&dir.join("cpu.cfs_quota_us")),
                        read_number(&dir.join("cpu.cfs_period_us")),
                    ),
                    _ => {}
                }
            }
        }
    }
    limits
}

/// The directory of a cgroup and its ancestors up to the mount point. In a container the path may
/// be the one on the host, which doesn't exist here: the mount point is then the container's cgroup.
fn cgroup_dirs(mount: &Path, cgroup_path: &str) -> Vec<PathBuf> {
    let mut dirs = vec![mount.to_path_buf()];
    for component in Path::new(cgroup_path).components() {
        if let Component::Normal(name) = component {
            dirs.push(dirs[dirs.len() - 1].join(name));
        }
    }
    dirs
}

/// `None` when there is no limit: `max` in cgroup v2, `-1` in cgroup v1.
fn read_number(file: &Path) -> Option<u64> {
    read_to_string(file).ok()?.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;
    use std::fs;

    const MIB: u64 = 1024 * 1024;

    /// A fake root directory, removed on drop.
    struct FakeRoot(PathBuf);

    impl FakeRoot {
        /// 16 GiB and 8 CPUs
        fn new(name: &str, cgroup: &str, files: &[(&str, &str)]) -> Self {
            let dir = format!("wukong-jaz-{}-{name}", std::process::id());
            let root = FakeRoot(std::env::temp_dir().join(dir));
            root.write(
                "proc/meminfo",
                "MemTotal:       16777216 kB\nMemFree: 1 kB\n",
            );
            root.write(
                "proc/self/status",
                "Name:\tjaz\nCpus_allowed_list:\t0-3,8-11\n",
            );
            root.write("proc/self/cgroup", cgroup);
            for (path, content) in files {
                root.write(&format!("sys/fs/cgroup/{path}"), content);
            }
            root
        }

        fn write(&self, path: &str, content: &str) {
            let file = self.0.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, content).unwrap();
        }
    }

    impl Drop for FakeRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[rstest]
    #[case::no_cgroup("none", "", &[], 16384, 8, false)]
    #[case::v2_container("v2", "0::/\n",
        &[("memory.max", "536870912\n"), ("cpu.max", "150000 100000\n")], 512, 2, true)]
    #[case::v2_unlimited("v2-max", "0::/\n",
        &[("memory.max", "max\n"), ("cpu.max", "max 100000\n")], 16384, 8, false)]
    #[case::v2_parent_limit("v2-parent", "0::/pod/app\n",
        &[("pod/memory.max", "1073741824\n"), ("pod/app/memory.max", "max\n"),
          ("pod/cpu.max", "50000 100000\n"), ("pod/app/cpu.max", "400000 100000\n")], 1024, 1, true)]
    #[case::v2_host_path_in_container("v2-host-path", "0::/../../docker/abc\n",
        &[("memory.max", "2147483648\n")], 2048, 8, true)]
    #[case::v1_container("v1", "5:memory:/docker/abc\n4:cpu,cpuacct:/docker/abc\n1:name=systemd:/\n",
        &[("memory/memory.limit_in_bytes", "2147483648\n"),
          ("cpu,cpuacct/cpu.cfs_quota_us", "200000\n"),
          ("cpu,cpuacct/cpu.cfs_period_us", "100000\n")], 2048, 2, true)]
    #[case::v1_unlimited("v1-max", "5:memory:/\n4:cpu,cpuacct:/\n0::/\n",
        &[("memory/memory.limit_in_bytes", "9223372036854771712\n"),
          ("cpu/cpu.cfs_quota_us", "-1\n"), ("cpu/cpu.cfs_period_us", "100000\n")], 16384, 8, false)]
    fn test_detect(
        #[case] name: &str,
        #[case] cgroup: &str,
        #[case] files: &[(&str, &str)],
        #[case] memory_mb: u64,
        #[case] cpus: u64,
        #[case] memory_limited: bool,
    ) {
        let root = FakeRoot::new(name, cgroup, files);
        let expected = Resources {
            memory: memory_mb * MIB,
            cpus,
            memory_limited,
        };
        assert_eq!(detect_from(&root.0), Some(expected));
    }

    #[test]
    fn test_unknown_resources() {
        assert_eq!(detect_from(Path::new("/no/such/root")), None);
    }
}
