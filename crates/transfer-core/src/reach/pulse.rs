//! How this computer is doing: numbers and names of programs, read only while a
//! device that may is looking. Making a [`Sampler`] is what begins it, and
//! dropping it ends it; there is no thread in between.
use super::Windows;
use protocol::reach::{Program, Pulse};
use std::path::PathBuf;
use sysinfo::{
    CpuRefreshKind, MemoryRefreshKind, ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System,
};

const BUSY: usize = 8;
const WINDOWS: usize = 12;

pub(super) struct Sampler {
    system: System,
    disk: PathBuf,
    windows: Option<Windows>,
}

impl Sampler {
    /// Waits a moment: how busy something is takes two looks. `None` where the
    /// system does not say.
    pub fn new(disk: PathBuf, windows: Option<Windows>) -> Option<Sampler> {
        let kind = RefreshKind::nothing()
            .with_cpu(CpuRefreshKind::nothing().with_usage())
            .with_memory(MemoryRefreshKind::nothing().with_ram());
        let system = System::new_with_specifics(kind).ok()?;
        let mut sampler = Sampler {
            system,
            disk,
            windows,
        };
        sampler.refresh();
        std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
        Some(sampler)
    }
    fn refresh(&mut self) {
        self.system.refresh_cpu_usage();
        (self.system).refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
        // Neither arguments nor environment are ever read.
        let kind = ProcessRefreshKind::nothing().with_cpu().with_memory();
        (self.system).refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    }
    pub fn look(&mut self) -> Pulse {
        self.refresh();
        let s = &self.system;
        let name = |p: &sysinfo::Process| super::plain(&p.name().to_string_lossy(), 60);
        let mut all: Vec<_> = (s.processes().values())
            // On Linux threads are listed as well.
            .filter(|p| p.thread_kind().is_none())
            .collect();
        all.sort_by(|a, b| b.cpu_usage().total_cmp(&a.cpu_usage()));
        let windows = self.windows.map(|windows| {
            let mut names: Vec<String> = vec![];
            for pid in windows() {
                let found = s.process(sysinfo::Pid::from_u32(pid)).map(name);
                if let Some(n) = found.filter(|n| !names.contains(n)) {
                    names.push(n);
                }
            }
            names.truncate(WINDOWS);
            names
        });
        Pulse {
            at: crate::now_ms(),
            cpu: s.global_cpu_usage().clamp(0., 100.),
            cores: s.cpus().len(),
            memory: [s.used_memory(), s.total_memory()],
            disk: [
                fs2::available_space(&self.disk).unwrap_or(0),
                fs2::total_space(&self.disk).unwrap_or(0),
            ],
            up: System::uptime().unwrap_or(0),
            busy: (all.iter().take(BUSY))
                .map(|p| Program {
                    name: name(p),
                    cpu: p.cpu_usage(),
                    memory: p.memory(),
                })
                .collect(),
            windows,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_numbers_are_those_of_a_computer() {
        let me = || vec![std::process::id(), u32::MAX, std::process::id()];
        let mut sampler = Sampler::new(std::env::temp_dir(), Some(me)).unwrap();
        let p = sampler.look();
        assert!(p.cores > 0 && (0. ..=100.).contains(&p.cpu));
        assert!(0 < p.memory[0] && p.memory[0] <= p.memory[1]);
        assert!(p.disk[0] <= p.disk[1] && p.disk[1] > 1 << 30);
        assert!(p.up > 0 && !p.busy.is_empty() && p.busy.len() <= BUSY);
        assert!(p.busy.is_sorted_by(|a, b| a.cpu >= b.cpu));
        // This program once, and nothing for a number that is nobody's.
        assert_eq!(p.windows.unwrap().len(), 1);
    }
}
