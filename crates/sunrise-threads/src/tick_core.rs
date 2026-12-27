//! Keep pool workers off the dedicated server tick thread's physical core on Linux.

#[cfg(target_os = "linux")]
pub(crate) use linux::avoid_tick_core;
#[cfg(target_os = "linux")]
pub use linux::mark_tick_core;

/// Records the calling tick thread's current CPU so pool workers avoid its physical core.
#[cfg(not(target_os = "linux"))]
pub fn mark_tick_core() {}

#[cfg(not(target_os = "linux"))]
pub(crate) fn avoid_tick_core() {}

#[cfg(target_os = "linux")]
mod linux {
    use std::cell::Cell;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicI32, Ordering};
    use std::time::{Duration, Instant};

    const UNSET: i32 = -1;
    const REPUBLISH_INTERVAL: Duration = Duration::from_secs(1);
    // `cpu_set_t` holds 1024 bits on Linux; using its size avoids musl's older `CPU_SETSIZE` of 128.
    const CPU_SET_BITS: usize = std::mem::size_of::<libc::cpu_set_t>() * 8;

    static TICK_CPU: AtomicI32 = AtomicI32::new(UNSET);
    static ALLOWED: OnceLock<Option<libc::cpu_set_t>> = OnceLock::new();

    thread_local! {
        static LAST_PUBLISHED: Cell<Option<(i32, Instant)>> = const { Cell::new(None) };
        static LAST_APPLIED: Cell<i32> = const { Cell::new(UNSET) };
    }

    /// Records the calling tick thread's current CPU without changing its affinity.
    /// A changed CPU is published at most once per [`REPUBLISH_INTERVAL`].
    pub fn mark_tick_core() {
        // SAFETY: `sched_getcpu` takes no arguments and reads the calling thread's current CPU.
        let cpu = unsafe { libc::sched_getcpu() };
        if cpu < 0 || cpu as usize >= CPU_SET_BITS {
            return;
        }
        let publish = LAST_PUBLISHED.with(|cell| {
            let Some((prev, at)) = cell.get() else {
                cell.set(Some((cpu, Instant::now())));
                return true;
            };
            if prev == cpu {
                return false;
            }
            let now = Instant::now();
            if now.duration_since(at) < REPUBLISH_INTERVAL {
                return false;
            }
            cell.set(Some((cpu, now)));
            true
        });
        if publish {
            // Snapshot before publishing so workers subtract from the process's original allowed set.
            allowed_cpus();
            TICK_CPU.store(cpu, Ordering::Relaxed);
        }
    }

    /// Moves the calling pool worker off the published tick core (scheduling hint).
    pub(crate) fn avoid_tick_core() {
        let cpu = TICK_CPU.load(Ordering::Relaxed);
        if cpu < 0 || cpu as usize >= CPU_SET_BITS || LAST_APPLIED.get() == cpu {
            return;
        }
        LAST_APPLIED.set(cpu);
        let Some(allowed) = allowed_cpus() else {
            return;
        };
        let mask = mask_without_core(allowed, &read_thread_siblings(cpu as usize));
        // SAFETY: pid 0 sets only the calling thread's own affinity from a live `cpu_set_t`.
        unsafe {
            libc::sched_setaffinity(0, std::mem::size_of::<libc::cpu_set_t>(), &mask);
        }
    }

    fn allowed_cpus() -> Option<&'static libc::cpu_set_t> {
        ALLOWED.get_or_init(current_affinity).as_ref()
    }

    fn current_affinity() -> Option<libc::cpu_set_t> {
        // SAFETY: `cpu_set_t` is plain integer words; all-zero is valid and cleared.
        let mut set: libc::cpu_set_t = unsafe { std::mem::zeroed() };
        // SAFETY: pid 0 reads the calling thread's own affinity into `set` of matching size.
        let rc =
            unsafe { libc::sched_getaffinity(0, std::mem::size_of::<libc::cpu_set_t>(), &mut set) };
        (rc == 0).then_some(set)
    }

    fn read_thread_siblings(cpu: usize) -> Vec<usize> {
        let path = format!("/sys/devices/system/cpu/cpu{cpu}/topology/thread_siblings_list");
        // Missing or unreadable sysfs topology (e.g. restricted containers) treats `cpu` as alone.
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let parsed = parse_cpu_list(&text);
                if parsed.is_empty() { vec![cpu] } else { parsed }
            }
            Err(_) => vec![cpu],
        }
    }

    fn parse_cpu_list(text: &str) -> Vec<usize> {
        let mut cpus = Vec::new();
        for part in text.trim().split(',') {
            if part.is_empty() {
                continue;
            }
            let range: Option<(usize, usize)> = match part.split_once('-') {
                Some((a, b)) => a.trim().parse().ok().zip(b.trim().parse().ok()),
                None => part.trim().parse().ok().map(|n| (n, n)),
            };
            let Some((start, end)) = range else {
                return Vec::new();
            };
            if start > end || start >= CPU_SET_BITS {
                continue;
            }
            cpus.extend(start..=end.min(CPU_SET_BITS - 1));
        }
        cpus
    }

    fn mask_without_core(allowed: &libc::cpu_set_t, siblings: &[usize]) -> libc::cpu_set_t {
        let mut mask = *allowed;
        for &cpu in siblings {
            if cpu < CPU_SET_BITS {
                // SAFETY: `cpu < CPU_SET_BITS` keeps the bit index within `mask`.
                unsafe { libc::CPU_CLR(cpu, &mut mask) };
            }
        }
        // SAFETY: reads bit counts from an initialized `cpu_set_t`.
        if unsafe { libc::CPU_COUNT(&mask) } == 0 {
            *allowed
        } else {
            mask
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn cpu_set(cpus: &[usize]) -> libc::cpu_set_t {
            // SAFETY: `cpu_set_t` is plain integer words; all-zero is valid and cleared.
            let mut set: libc::cpu_set_t = unsafe { std::mem::zeroed() };
            for &cpu in cpus {
                assert!(cpu < CPU_SET_BITS);
                // SAFETY: `cpu < CPU_SET_BITS` keeps the bit index within `set`.
                unsafe { libc::CPU_SET(cpu, &mut set) };
            }
            set
        }

        fn cpu_equal(a: &libc::cpu_set_t, b: &libc::cpu_set_t) -> bool {
            // SAFETY: compares two initialized `cpu_set_t` values.
            unsafe { libc::CPU_EQUAL(a, b) }
        }

        struct ResetTickCpu(i32);

        impl Drop for ResetTickCpu {
            fn drop(&mut self) {
                TICK_CPU.store(self.0, Ordering::Relaxed);
                LAST_PUBLISHED.set(None);
            }
        }

        #[test]
        fn parses_sibling_list_formats() {
            assert_eq!(parse_cpu_list("0-1\n"), [0, 1]);
            assert_eq!(parse_cpu_list("0,4\n"), [0, 4]);
            assert_eq!(parse_cpu_list("0-1,8-9\n"), [0, 1, 8, 9]);
            assert_eq!(parse_cpu_list("0,4-5,12\n"), [0, 4, 5, 12]);
            assert_eq!(parse_cpu_list("3\n"), [3]);
            assert_eq!(parse_cpu_list(""), Vec::<usize>::new());
            assert_eq!(parse_cpu_list("bad\n"), Vec::<usize>::new());
            assert_eq!(parse_cpu_list("5-2\n"), Vec::<usize>::new());
            assert_eq!(parse_cpu_list("0,1024\n"), [0]);
            assert_eq!(parse_cpu_list("1022-1030\n"), [1022, 1023]);
            assert_eq!(parse_cpu_list("1024-1030\n"), Vec::<usize>::new());
        }

        #[test]
        fn mask_excludes_core_siblings_respecting_allowed_set() {
            let allowed = cpu_set(&[0, 1, 2, 3]);
            assert!(cpu_equal(
                &mask_without_core(&allowed, &[0, 2]),
                &cpu_set(&[1, 3])
            ));

            let single_core = cpu_set(&[0, 1]);
            assert!(cpu_equal(
                &mask_without_core(&single_core, &[0, 1]),
                &single_core
            ));

            let restricted = cpu_set(&[2, 3, 5]);
            assert!(cpu_equal(
                &mask_without_core(&restricted, &[0, 2]),
                &cpu_set(&[3, 5])
            ));

            assert!(cpu_equal(
                &mask_without_core(&single_core, &[CPU_SET_BITS, 0]),
                &cpu_set(&[1])
            ));
        }

        #[test]
        fn spawned_thread_avoids_published_tick_core() {
            let before = current_affinity().expect("sched_getaffinity");
            let _reset = ResetTickCpu(TICK_CPU.load(Ordering::Relaxed));
            mark_tick_core();
            let published = TICK_CPU.load(Ordering::Relaxed);
            assert!(published >= 0 && (published as usize) < CPU_SET_BITS);
            let after = current_affinity().expect("sched_getaffinity");
            assert!(cpu_equal(&before, &after));

            let worker = std::thread::spawn(|| {
                avoid_tick_core();
                current_affinity().expect("sched_getaffinity")
            })
            .join()
            .unwrap();

            let expected = mask_without_core(&before, &read_thread_siblings(published as usize));
            assert!(cpu_equal(&worker, &expected));
            if !cpu_equal(&before, &expected) {
                // SAFETY: `published` was bounds-checked above against `CPU_SET_BITS`.
                assert!(!unsafe { libc::CPU_ISSET(published as usize, &worker) });
            }
        }
    }
}
