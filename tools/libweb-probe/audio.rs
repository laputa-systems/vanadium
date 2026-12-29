use std::cell::RefCell;
use std::sync::Weak;

const DEVICE_RATE: u32 = 48_000;
const CHANNELS: usize = 2;
const BLOCK_SAMPLES: usize = 480 * CHANNELS;
const PERIOD_NS: i64 = 10_000_000;

struct Mixer {
    contexts: Vec<Weak<RealtimeAudioRenderer>>,
    next: Option<i64>,
}

thread_local! {
    static MIXER: RefCell<Mixer> = const { RefCell::new(Mixer { contexts: Vec::new(), next: None }) };
}

impl Mixer {
    fn poll(&mut self, output: &mut [u8], delay: &mut u32) -> bool {
        let mut running = false;
        self.contexts.retain(|weak| {
            let Some(context) = weak.upgrade() else { return false; };
            if context.shutting_down.load(Ordering::SeqCst) { return false; }
            running |= !context.suspended.load(Ordering::SeqCst);
            true
        });
        if !running {
            self.next = None;
            return false;
        }
        let now = MonotonicTime::now().nanoseconds();
        let deadline = self.next.unwrap_or(now);
        let ready = now >= deadline;
        let next = if ready {
            let mut mixed = [0.0_f32; BLOCK_SAMPLES];
            let mut block = [0.0_f32; BLOCK_SAMPLES];
            for context in self.contexts.iter().filter_map(Weak::upgrade) {
                if context.suspended.load(Ordering::SeqCst) { continue; }
                context.fill_output_buffer(&mut block, now);
                for (sample, add) in mixed.iter_mut().zip(block) {
                    if add.is_finite() { *sample += add; }
                }
            }
            for (bytes, sample) in output.chunks_exact_mut(2).zip(mixed) {
                let pcm = (sample.clamp(-1.0, 1.0) * 32767.0).round() as i16;
                bytes.copy_from_slice(&pcm.to_le_bytes());
            }
            // Keep a steady deadline across late polls without replaying a backlog.
            if now - deadline < PERIOD_NS { deadline + PERIOD_NS } else { now + PERIOD_NS }
        } else {
            deadline
        };
        self.next = Some(next);
        let millis = ((next - now + 999_999) / 1_000_000) as u32;
        if *delay == 0 || *delay > millis { *delay = millis; }
        ready
    }
}

/// # Safety
/// The page lends separate writable sample and wake slots for this poll.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lb_poll_audio(output: *mut u8, capacity: usize, delay: &mut u32) -> i32 {
    if capacity != BLOCK_SAMPLES * 2 || output.is_null() { return -1; }
    // SAFETY: The caller supplies the initialized, exclusive output block.
    let bytes = unsafe { std::slice::from_raw_parts_mut(output, capacity) };
    MIXER.with_borrow_mut(|mixer| i32::from(mixer.poll(bytes, delay)))
}
