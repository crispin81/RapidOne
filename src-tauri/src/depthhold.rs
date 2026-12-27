//! The depth models' stay on the graphics card (Chris, 24 Dec: "after 20 seconds free creative gpu
//! use"). MoGe-2 (`scene`), Depth Anything V2 (`depth`) and the High quality model (`hq`) used to stay
//! loaded until RapidOne closed, and on Linux and a Mac ONNX Runtime keeps one graphics context for
//! every model, so anything GPU (Smarter) Remove had used stayed with them (22 Dec: 7.7 GB).
//!
//! Now they go 20 s after the Creative panels close (`hold`), or 20 s after their last use while the
//! panels are closed (a depth mask, an export), and at once when a GPU (Smarter) removal starts, also
//! with Creative open (`for_removal`). The two don't share the card: a model needed while a removal
//! runs waits for it, then takes the idle remover off first (`gpumax::unload`). Each loads again when
//! next needed; depth already found is in the folder's cache and needs no model. A model on the CPU
//! stays: it holds no graphics memory.

use std::sync::{Arc, Mutex, MutexGuard, RwLock, RwLockWriteGuard};
use std::time::{Duration, Instant};

const RELEASE_AFTER: Duration = Duration::from_secs(20);
/// The longest letting go waits for a run in progress, which keeps its model until it's done.
const RUN_WAIT: Duration = Duration::from_secs(10);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Who may load a model on the card: the depth models (read) or a GPU (Smarter) removal (write, for as
/// long as it runs). Always taken before a model's slot and before `gpumax`'s own lock.
static CARD: RwLock<()> = RwLock::new(());

/// A GPU (Smarter) removal starts: the depth models go, and none loads until the guard is dropped.
pub fn for_removal() -> RwLockWriteGuard<'static, ()> {
    let card = CARD.write().unwrap_or_else(|e| e.into_inner());
    release_now();
    card
}

enum Slot<T> {
    /// Not asked for yet.
    New,
    /// Not installed, or it wouldn't start: not tried again.
    Missing,
    /// The model, what it runs on, and whether it goes when released: it's on a graphics card, or was
    /// before and loaded on the CPU this time (the card full, say), so the card is tried again.
    Loaded(Arc<T>, &'static str, bool),
    /// Let go of; what it ran on is remembered.
    Released(&'static str),
}

/// A model built when first needed and let go of by `release`, then built again when next needed.
pub struct Held<T>(Mutex<Slot<T>>);

impl<T> Held<T> {
    pub const fn new() -> Self {
        Held(Mutex::new(Slot::New))
    }

    /// The model, built with `build` (it and what it runs on) if it isn't loaded. A run still using it
    /// keeps its own until it's done, should it be let go of meanwhile.
    pub fn get(&self, build: impl FnOnce() -> Option<(T, String)>) -> Option<Arc<T>> {
        if let Slot::Loaded(m, ..) = &*lock(&self.0) {
            return Some(m.clone());
        }
        // Not while a removal runs: both wouldn't fit on the card.
        let _card = CARD.read().unwrap_or_else(|e| e.into_inner());
        let mut slot = lock(&self.0);
        let before = match &*slot {
            Slot::Loaded(m, ..) => return Some(m.clone()),
            Slot::Missing => return None,
            Slot::New => None,
            Slot::Released(ep) => Some(*ep),
        };
        let Some((model, ep)) = build() else {
            // One that ran before is installed: it's tried again next time.
            if before.is_none() {
                *slot = Slot::Missing;
            }
            return None;
        };
        let ep = before.filter(|b| *b == ep).unwrap_or_else(|| Box::leak(ep.into_boxed_str()));
        let model = Arc::new(model);
        *slot = Slot::Loaded(model.clone(), ep, ep != "CPU" || before.is_some());
        Some(model)
    }

    /// What it runs on, if it has been loaded this session (without loading it again).
    pub fn ep(&self) -> Option<&'static str> {
        match &*lock(&self.0) {
            Slot::Loaded(_, ep, _) | Slot::Released(ep) => Some(ep),
            _ => None,
        }
    }

    /// Lets go of the model if it's on a graphics card (or should be), once a run using it is done.
    /// True if there was one.
    pub fn release(&self) -> bool {
        self.release_within(RUN_WAIT)
    }

    fn release_within(&self, wait: Duration) -> bool {
        let model = {
            let mut slot = lock(&self.0);
            let (model, ep) = match &*slot {
                Slot::Loaded(m, ep, true) => (Arc::downgrade(m), *ep),
                _ => return false,
            };
            *slot = Slot::Released(ep);
            model
        };
        let from = Instant::now();
        while model.strong_count() > 0 && from.elapsed() < wait {
            std::thread::sleep(Duration::from_millis(10));
        }
        true
    }
}

/// Lets go of every depth model on the graphics card now.
fn release_now() {
    // All three, whatever the first says.
    let released = [crate::scene::release(), crate::depth::release(), crate::hq::release()];
    if released.contains(&true) {
        // ONNX Runtime keeps its WebGPU context while any model uses it, so the noise model's goes too,
        // as when GPU (Smarter) unloads. DirectML (Windows) has no such shared context.
        if cfg!(not(windows)) {
            crate::denoise::release();
        }
        eprintln!("[depth] the depth models let go of the graphics card");
    }
}

struct Watch {
    /// The Creative panels are on screen: the models stay.
    open: bool,
    due: Option<Instant>,
    running: bool,
}

/// Runs `then` once `after` has passed since the last `touch` with the panels closed.
struct Timer {
    state: Mutex<Watch>,
    after: Duration,
    then: fn(),
}

impl Timer {
    const fn new(after: Duration, then: fn()) -> Self {
        Timer { state: Mutex::new(Watch { open: false, due: None, running: false }), after, then }
    }

    fn hold(&'static self, open: bool) {
        lock(&self.state).open = open;
        self.touch();
    }

    fn touch(&'static self) {
        let mut s = lock(&self.state);
        s.due = (!s.open).then(|| Instant::now() + self.after);
        if s.due.is_none() || s.running {
            return;
        }
        s.running = true;
        drop(s);
        std::thread::spawn(move || loop {
            let mut s = lock(&self.state);
            let Some(due) = s.due else {
                s.running = false;
                return;
            };
            let now = Instant::now();
            if now >= due {
                s.due = None;
                s.running = false;
                drop(s);
                (self.then)();
                return;
            }
            drop(s);
            std::thread::sleep(due - now);
        });
    }
}

static TIMER: Timer = Timer::new(RELEASE_AFTER, release_now);

/// The Creative panels opened (`true`) or closed (`false`).
pub fn hold(open: bool) {
    TIMER.hold(open);
}

/// A depth model is being used: with the Creative panels closed, the 20 s start again.
pub fn used() {
    TIMER.touch();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn released_and_built_again() {
        let held = Held::<u32>::new();
        assert_eq!(held.ep(), None);
        assert_eq!(held.get(|| Some((1, "WebGPU".into()))).as_deref(), Some(&1));
        assert_eq!(held.get(|| panic!("built twice")).as_deref(), Some(&1));
        let running = held.get(|| None).unwrap();
        assert!(held.release_within(Duration::from_millis(50)));
        assert!(!held.release());
        // A run in progress keeps its own, and what it ran on is known without loading it.
        assert_eq!(*running, 1);
        assert_eq!(held.ep(), Some("WebGPU"));
        // Failing to load again (the card full, say) isn't "not installed".
        assert!(held.get(|| None).is_none());
        assert_eq!(held.get(|| Some((2, "CPU".into()))).as_deref(), Some(&2));
        assert_eq!(held.ep(), Some("CPU"));
        // It was on the card before: let go of, so the card is tried again.
        assert!(held.release());
        assert_eq!(held.get(|| Some((3, "WebGPU".into()))).as_deref(), Some(&3));
    }

    #[test]
    fn letting_go_waits_for_a_run() {
        let held = Held::<u32>::new();
        let running = held.get(|| Some((1, "WebGPU".into()))).unwrap();
        let from = Instant::now();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(running);
        });
        assert!(held.release());
        assert!(from.elapsed() >= Duration::from_millis(300) && from.elapsed() < Duration::from_secs(5));
        t.join().unwrap();
    }

    #[test]
    fn a_model_only_ever_on_the_cpu_stays() {
        let held = Held::<u32>::new();
        assert!(held.get(|| Some((1, "CPU".into()))).is_some());
        assert!(!held.release());
    }

    #[test]
    fn nothing_loads_while_a_removal_runs() {
        static HELD: Held<u32> = Held::new();
        let removal = for_removal();
        let t = std::thread::spawn(|| HELD.get(|| Some((1, "WebGPU".into()))).map(|m| *m));
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(HELD.ep(), None);
        drop(removal);
        assert_eq!(t.join().unwrap(), Some(1));
        // Already loaded (one on the CPU, say): used at once, removal or not.
        let _removal = for_removal();
        assert!(HELD.get(|| None).is_some());
    }

    #[test]
    fn a_missing_model_is_tried_once() {
        let held = Held::<u32>::new();
        assert!(held.get(|| None).is_none());
        assert!(held.get(|| panic!("tried again")).is_none());
        assert!(!held.release());
    }

    #[test]
    fn the_timer_waits_for_the_panels_and_the_last_use() {
        static N: AtomicUsize = AtomicUsize::new(0);
        static T: Timer = Timer::new(Duration::from_millis(400), || {
            N.fetch_add(1, Ordering::SeqCst);
        });
        let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
        // Open: never, however long.
        T.hold(true);
        T.touch();
        wait(700);
        assert_eq!(N.load(Ordering::SeqCst), 0);
        // Closed and opened again within the time: still not.
        T.hold(false);
        wait(150);
        T.hold(true);
        wait(700);
        assert_eq!(N.load(Ordering::SeqCst), 0);
        // Closed: once, the time counted from the last use.
        T.hold(false);
        wait(250);
        T.touch();
        wait(250);
        assert_eq!(N.load(Ordering::SeqCst), 0);
        wait(500);
        assert_eq!(N.load(Ordering::SeqCst), 1);
        wait(600);
        assert_eq!(N.load(Ordering::SeqCst), 1);
        // Used with the panels closed (a depth mask): again.
        T.touch();
        wait(700);
        assert_eq!(N.load(Ordering::SeqCst), 2);
    }
}
