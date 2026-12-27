use arrayvec::ArrayVec;

use crate::cdrom::ResponseType;
use crate::consts::HBLANK_DURATION;
use crate::consts::LINE_DURATION;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TimerInterrupt {
    pub which: usize,
    pub toggle: bool,
}

#[derive(PartialEq, Clone, Eq)]
pub enum Event {
    VBlankStart,
    VBlankEnd,
    HBlankStart,
    HBlankEnd,
    Timer(TimerInterrupt),
    CdromResultIrq(ResponseType),
    SerialSend,
    DsrOff,
    SpuTick,
}

pub struct Task {
    pub event: Event,
    pub cycle: u64,
    pub repeat: Option<u64>,
}

#[derive(Default)]
pub struct EventScheduler {
    sysclk: u64,
    tasks: ArrayVec<Task, 32>,
}

impl EventScheduler {
    pub const fn sysclk(&self) -> u64 {
        self.sysclk
    }

    pub const fn advance(&mut self, used_cycles: u64) {
        self.sysclk += used_cycles;
    }

    pub fn get_next_event(&mut self) -> Option<Event> {
        if self.sysclk < self.tasks.first()?.cycle {
            return None;
        }

        let task = self.tasks.remove(0);

        if let Some(cycles) = task.repeat {
            // Count from when the event was due and not from when it was noticed, or every
            // repetition would be a little late. An event that comes more often than it can be
            // handled counts from now, so that it does not keep the others waiting.
            let due = task.cycle + cycles;
            let cycle = if due > self.sysclk {
                due
            } else {
                self.sysclk + cycles
            };
            self.insert(task.event.clone(), cycle, Some(cycles));
        }

        Some(task.event)
    }

    pub fn unschedule(&mut self, event: &Event) {
        self.tasks.retain(|e| e.event != *event);
    }

    pub fn schedule(&mut self, event: Event, cycles_length: u64, repeat: Option<u64>) {
        self.unschedule(&event);

        self.insert(event, self.sysclk + cycles_length, repeat);
    }

    fn insert(&mut self, event: Event, cycle: u64, repeat: Option<u64>) {
        let pos = self
            .tasks
            .iter()
            .position(|e| e.cycle > cycle)
            .unwrap_or(self.tasks.len());

        self.tasks.insert(
            pos,
            Task {
                event,
                cycle,
                repeat,
            },
        );
    }

    pub fn init_with_events(&mut self) {
        self.schedule(
            Event::VBlankStart,
            LINE_DURATION * 240,
            Some(LINE_DURATION * 263),
        );

        self.schedule(
            Event::VBlankEnd,
            LINE_DURATION * 263,
            Some(LINE_DURATION * 263),
        );

        self.schedule(
            Event::HBlankStart,
            LINE_DURATION - HBLANK_DURATION,
            Some(LINE_DURATION),
        );

        self.schedule(Event::HBlankEnd, LINE_DURATION, Some(LINE_DURATION));

        // SPU clocks at 44100Hz, which translates to 768 cycles
        self.schedule(Event::SpuTick, 768, Some(768));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repeated_event_keeps_its_rate() {
        let mut scheduler = EventScheduler::default();
        scheduler.schedule(Event::SpuTick, 768, Some(768));

        let mut ticks = 0;
        while scheduler.sysclk() < 768_000 {
            scheduler.advance(40);
            ticks += u32::from(scheduler.get_next_event().is_some());
        }

        assert_eq!(ticks, 1000);
    }

    #[test]
    fn a_very_frequent_event_leaves_time_for_others() {
        for cycles in [0, 1, 8] {
            let timer = Event::Timer(TimerInterrupt {
                which: 0,
                toggle: false,
            });
            let mut scheduler = EventScheduler::default();
            scheduler.schedule(timer, cycles, Some(cycles));
            scheduler.schedule(Event::VBlankStart, 1000, None);

            let mut seen = false;
            for _ in 0..50 {
                scheduler.advance(40);
                seen |= matches!(scheduler.get_next_event(), Some(Event::VBlankStart));
            }

            assert!(seen, "with an event every {cycles} cycles");
        }
    }
}
