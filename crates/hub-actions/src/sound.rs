//! Гучність звуку, який зараз грає комп'ютер, за смугами. Мікрофона не чіпає, нічого не зберігає.

use hub_core::live::BANDS;
use std::collections::VecDeque;
use std::f32::consts::PI;
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::core::Result;

/// Скільки відліків розкладаємо за раз. Степінь двійки.
const SIZE: usize = 2048;
/// Після такої тиші потік закриваємо: відкритий не дає комп'ютеру заснути.
const QUIET: Duration = Duration::from_secs(5);
/// Як часто перевіряти, чи звук не перейшов на інший пристрій.
const CHECK: Duration = Duration::from_secs(2);

/// Звук типового пристрою відтворення. Живе в одному потоці.
pub struct Sound {
    all: IMMDeviceEnumerator,
    id: String,
    meter: IAudioMeterInformation,
    device: IMMDevice,
    stream: Option<Stream>,
    samples: VecDeque<f32>,
    heard: Instant,
    checked: Instant,
}

struct Stream {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    channels: usize,
    rate: f32,
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: потік наш і вже запущений.
        let _ = unsafe { self.client.Stop() };
    }
}

impl Stream {
    fn open(device: &IMMDevice) -> Result<Self> {
        // SAFETY: формат Windows виділяє сама, після Initialize він не потрібен і ми його звільняємо.
        unsafe {
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let format = client.GetMixFormat()?;
            let (channels, rate, bits) = {
                let f = &*format;
                (f.nChannels, f.nSamplesPerSec, f.wBitsPerSample)
            };
            // 200 мс запасу, в одиницях по 100 нс.
            let started = client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                2_000_000,
                0,
                format,
                None,
            );
            CoTaskMemFree(Some(format.cast()));
            started?;
            // Спільний потік Windows завжди змішує у 32-бітних дробових числах.
            if bits != 32 || channels == 0 {
                return Err(AUDCLNT_E_UNSUPPORTED_FORMAT.into());
            }
            let capture = client.GetService()?;
            client.Start()?;
            Ok(Self {
                client,
                capture,
                channels: channels.into(),
                rate: rate as f32,
            })
        }
    }

    /// Дописує все, що зіграло від минулого разу.
    fn take(&self, to: &mut VecDeque<f32>) -> Result<()> {
        // SAFETY: буфер чинний до ReleaseBuffer, його розмір - кадри на канали.
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                self.capture
                    .GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                let count = frames as usize;
                if data.is_null() || flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    to.extend(std::iter::repeat_n(0.0, count));
                } else {
                    let all = std::slice::from_raw_parts(data.cast::<f32>(), count * self.channels);
                    let mono = all.chunks_exact(self.channels);
                    to.extend(mono.map(|c| c.iter().sum::<f32>() / self.channels as f32));
                }
                self.capture.ReleaseBuffer(frames)?;
            }
        }
        Ok(())
    }
}

impl Sound {
    /// Викликати в тому потоці, де значення й житиме.
    pub fn open() -> Result<Self> {
        // SAFETY: потік сам відкриває COM; повторний виклик нешкідливий.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = all.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let now = Instant::now();
            Ok(Self {
                id: name(&device)?,
                meter: device.Activate(CLSCTX_ALL, None)?,
                device,
                all,
                stream: None,
                samples: VecDeque::new(),
                heard: now,
                checked: now,
            })
        }
    }

    /// Гучність кожної смуги, від 0 до 1. `gain` - чутливість. Помилка: пристрій зник або його
    /// змінили, тоді відкрити звук знову.
    pub fn levels(&mut self, gain: f32) -> Result<[f32; BANDS]> {
        if self.checked.elapsed() > CHECK {
            self.checked = Instant::now();
            // SAFETY: виклики без вказівників.
            let now = unsafe { self.all.GetDefaultAudioEndpoint(eRender, eConsole)? };
            if name(&now)? != self.id {
                return Err(AUDCLNT_E_DEVICE_INVALIDATED.into());
            }
        }
        // Вимірювач гучності працює й без відкритого потоку.
        // SAFETY: виклик без вказівників.
        if unsafe { self.meter.GetPeakValue()? } > 0.0001 {
            self.heard = Instant::now();
            if self.stream.is_none() {
                self.stream = Some(Stream::open(&self.device)?);
            }
        } else if self.heard.elapsed() > QUIET {
            self.stream = None;
            self.samples.clear();
        }
        let Some(stream) = &self.stream else {
            return Ok([0.0; BANDS]);
        };
        let before = self.samples.len();
        stream.take(&mut self.samples)?;
        if self.samples.len() == before {
            // Коли нічого не грає, Windows не дає й тиші.
            self.samples.extend([0.0; SIZE / 4]);
        }
        let extra = self.samples.len().saturating_sub(SIZE);
        self.samples.drain(..extra);
        Ok(bands(self.samples.make_contiguous(), stream.rate, gain))
    }
}

fn name(device: &IMMDevice) -> Result<String> {
    // SAFETY: рядок виділила Windows, звільняємо після копіювання.
    unsafe {
        let id = device.GetId()?;
        let text = id.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id.0.cast()));
        Ok(text)
    }
}

/// Смуги 40 Гц - 14 кГц, рівні на слух, як в AULA Toolkit (`bandLevels`).
fn bands(samples: &[f32], rate: f32, gain: f32) -> [f32; BANDS] {
    let (mut re, mut im) = ([0.0; SIZE], [0.0; SIZE]);
    let start = SIZE - samples.len().min(SIZE);
    for (i, (to, v)) in re[start..].iter_mut().zip(samples).enumerate() {
        let window = 0.5 - 0.5 * (2.0 * PI * (start + i) as f32 / SIZE as f32).cos();
        *to = v * window;
    }
    fourier(&mut re, &mut im);
    let half = SIZE / 2;
    let step = rate / SIZE as f32;
    let (low, high) = (40.0f32, 14_000.0f32);
    std::array::from_fn(|b| {
        let edge = |b: usize| low * (high / low).powf(b as f32 / BANDS as f32);
        let from = ((edge(b) / step) as usize).min(half - 1);
        let to = ((edge(b + 1) / step).ceil() as usize).clamp(from + 1, half);
        let peak = (from..to).map(|i| re[i].hypot(im[i])).fold(0.0, f32::max);
        // Повна гучність одного тону дає SIZE / 4 через вікно.
        let decibels = 20.0 * (peak / (SIZE as f32 / 4.0)).max(1e-9).log10();
        ((decibels + 70.0) / 55.0 * gain).clamp(0.0, 1.0)
    })
}

/// Швидке перетворення Фур'є на місці.
fn fourier(re: &mut [f32; SIZE], im: &mut [f32; SIZE]) {
    let bits = SIZE.trailing_zeros();
    for i in 0..SIZE {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut size = 2;
    while size <= SIZE {
        let half = size / 2;
        for k in 0..half {
            let angle = -PI * k as f32 / half as f32;
            let (sin, cos) = angle.sin_cos();
            for i in (k..SIZE).step_by(size) {
                let j = i + half;
                let (r, m) = (re[j] * cos - im[j] * sin, re[j] * sin + im[j] * cos);
                (re[j], im[j]) = (re[i] - r, im[i] - m);
                re[i] += r;
                im[i] += m;
            }
        }
        size *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Справжній звук цього комп'ютера: `cargo test -p hub-actions -- --ignored --nocapture sound`.
    /// Лише слухає, нічого не змінює.
    #[test]
    #[ignore = "потрібен пристрій відтворення"]
    fn this_computer_can_be_heard() {
        let mut sound = Sound::open().expect("output device");
        sound.stream = Some(Stream::open(&sound.device).expect("loopback"));
        let start = Instant::now();
        for _ in 0..25 {
            let levels = sound.levels(1.0).expect("levels");
            assert!(levels.iter().all(|l| (0.0..=1.0).contains(l)));
            std::thread::sleep(Duration::from_millis(40));
        }
        println!("25 кадрів за {:?}", start.elapsed());
    }

    #[test]
    fn a_tone_lights_its_own_band() {
        let tone = |hz: f32, loud: f32| -> Vec<f32> {
            let step = 2.0 * PI * hz / 48_000.0;
            (0..SIZE).map(|i| (i as f32 * step).sin() * loud).collect()
        };
        let loudest = |levels: [f32; BANDS]| {
            let all = levels.iter().enumerate();
            all.max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0
        };
        assert_eq!(bands(&[0.0; SIZE], 48_000.0, 1.0), [0.0; BANDS]);
        // 1000 Гц: log(25) / log(350) * 16 = 8,8.
        assert_eq!(loudest(bands(&tone(1000.0, 0.1), 48_000.0, 1.0)), 8);
        assert_eq!(loudest(bands(&tone(10_000.0, 0.1), 48_000.0, 1.0)), 15);
        assert!(loudest(bands(&tone(60.0, 0.1), 48_000.0, 1.0)) <= 2);
        let (quiet, loud) = (tone(1000.0, 0.01), tone(1000.0, 0.5));
        let level = |s: &[f32]| bands(s, 48_000.0, 1.0)[8];
        assert!(level(&quiet) + 0.3 < level(&loud));
        // Напівпорожній запас теж рахується.
        assert!(bands(&loud[..500], 48_000.0, 1.0)[8] > 0.2);
    }
}
