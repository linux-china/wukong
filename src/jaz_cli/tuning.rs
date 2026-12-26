//! JVM flags for a dedicated container or virtual machine.
//!
//! Microsoft doesn't publish the flags chosen by Azure jaz. These follow its public guidance for
//! Java in containers: <https://learn.microsoft.com/azure/developer/java/containers/overview>

use super::java::JdkInfo;
use super::resources::Resources;

const MIB: u64 = 1024 * 1024;
/// Metaspace, code cache, thread stacks and GC structures don't live in the heap
const NON_HEAP_MEMORY: u64 = 256 * MIB;
/// Heaps above this size are for a mostly concurrent collector
const LARGE_HEAP: u64 = 4096 * MIB;

const GC_FLAGS: [&str; 9] = [
    "UseSerialGC",
    "UseParallelGC",
    "UseParallelOldGC",
    "UseConcMarkSweepGC",
    "UseParNewGC",
    "UseG1GC",
    "UseZGC",
    "UseShenandoahGC",
    "UseEpsilonGC",
];

/// Flags for the detected JDK and resources. With `user_options` they win over the tuning flags
/// of the user, provided that they come later on the command line.
pub fn tuning_flags(
    jdk: &JdkInfo,
    resources: &Resources,
    user_options: Option<&[String]>,
) -> Vec<String> {
    let heap = heap_size(resources.memory);
    // fixed sizes: old JDKs ignore cgroup v2, and RAM percentages lose against -Xmx of the user
    let mut flags = vec![format!("-Xmx{}m", heap / MIB)];
    if resources.memory_limited {
        // the memory is reserved for this JVM: no need to give it back to the OS
        flags.push(format!("-Xms{}m", heap / MIB));
    } else if user_options.is_some() {
        // an initial heap set by the user may exceed the new maximum: back to the JVM default
        flags.push(format!("-Xms{}m", (resources.memory / 64 / MIB).max(8)));
    }
    if jdk.hotspot {
        let gc = garbage_collector(resources.cpus, heap);
        // the JVM refuses to start with more than one collector
        for option in user_options.unwrap_or_default() {
            if let Some(user_gc) = option.strip_prefix("-XX:+")
                && user_gc != gc
                && GC_FLAGS.contains(&user_gc)
            {
                flags.push(format!("-XX:-{user_gc}"));
            }
        }
        flags.push(format!("-XX:+{gc}"));
    }
    flags
}

/// 75% of the memory, or down to 50% in small containers to leave room for non-heap memory.
fn heap_size(memory: u64) -> u64 {
    (memory / 4 * 3)
        .min(memory.saturating_sub(NON_HEAP_MEMORY))
        .max(memory / 2)
}

fn garbage_collector(cpus: u64, heap: u64) -> &'static str {
    if cpus < 2 {
        "UseSerialGC"
    } else if heap <= LARGE_HEAP {
        "UseParallelGC"
    } else {
        "UseG1GC"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    fn jdk(hotspot: bool) -> JdkInfo {
        JdkInfo {
            major: 21,
            vendor: "Microsoft".to_string(),
            hotspot,
        }
    }

    fn resources(memory_mb: u64, cpus: u64, memory_limited: bool) -> Resources {
        Resources {
            memory: memory_mb * MIB,
            cpus,
            memory_limited,
        }
    }

    #[rstest]
    #[case(256, 1, true, "-Xmx128m -Xms128m -XX:+UseSerialGC")]
    #[case(512, 2, true, "-Xmx256m -Xms256m -XX:+UseParallelGC")]
    #[case(768, 2, true, "-Xmx512m -Xms512m -XX:+UseParallelGC")]
    #[case(1024, 1, true, "-Xmx768m -Xms768m -XX:+UseSerialGC")]
    #[case(4096, 2, true, "-Xmx3072m -Xms3072m -XX:+UseParallelGC")]
    #[case(8192, 4, true, "-Xmx6144m -Xms6144m -XX:+UseG1GC")]
    #[case(16384, 4, false, "-Xmx12288m -XX:+UseG1GC")]
    fn test_tuning_flags(
        #[case] memory_mb: u64,
        #[case] cpus: u64,
        #[case] memory_limited: bool,
        #[case] expected: &str,
    ) {
        let resources = resources(memory_mb, cpus, memory_limited);
        let flags = tuning_flags(&jdk(true), &resources, None);
        assert_eq!(flags.join(" "), expected);
    }

    #[test]
    fn test_only_heap_for_other_vms() {
        let flags = tuning_flags(&jdk(false), &resources(4096, 2, true), None);
        assert_eq!(flags.join(" "), "-Xmx3072m -Xms3072m");
    }

    #[test]
    fn test_override_user_flags() {
        let user = ["-Xms9g", "-XX:+UseZGC", "-XX:+UseG1GC", "-XX:+UseTLAB"].map(String::from);
        let flags = tuning_flags(&jdk(true), &resources(16384, 4, false), Some(&user));
        assert_eq!(
            flags.join(" "),
            "-Xmx12288m -Xms256m -XX:-UseZGC -XX:+UseG1GC"
        );
    }
}
