//! The sound a session hands over: a RIFF WAVE file of integer PCM (8, 16, 24 or 32 bits) or 32-bit float samples, one
//! or more channels, at any rate; the first two channels play left and right, and one channel plays on both. A sound
//! keeps the file's own samples, so it never takes more memory than its file; a voice reads them at its own rate.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wave<'a> {
    pub channels: u16,
    pub rate: u32,
    pub bits: u16,
    pub float: bool,
    pub data: &'a [u8],
}

const FORMAT_PCM: u16 = 1;
const FORMAT_FLOAT: u16 = 3;
const FORMAT_EXTENSIBLE: u16 = 0xfffe;

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

pub fn parse(bytes: &[u8]) -> Result<Wave<'_>, &'static str> {
    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return Err("the sound is no RIFF WAVE file");
    }
    let (mut format, mut data) = (None, None);
    let mut at = 12usize;
    while let (Some(id), Some(length)) = (bytes.get(at..at + 4), u32_at(bytes, at + 4)) {
        let body = &bytes[at + 8..];
        let length = length as usize;
        let body = &body[..length.min(body.len())];
        match id {
            b"fmt " => format = Some(body),
            b"data" => data = Some(body),
            _ => {}
        }
        at = length
            .checked_add(length & 1)
            .and_then(|padded| padded.checked_add(8))
            .and_then(|step| at.checked_add(step))
            .ok_or("a chunk of the WAVE file names a length past any file")?;
    }
    let format = format.ok_or("the WAVE file has no fmt chunk")?;
    let data = data.ok_or("the WAVE file has no data chunk")?;
    let (tag, channels, rate, bits) = (u16_at(format, 0), u16_at(format, 2), u32_at(format, 4), u16_at(format, 14));
    let (Some(mut tag), Some(channels), Some(rate), Some(bits)) = (tag, channels, rate, bits) else {
        return Err("the WAVE file's fmt chunk is cut short");
    };
    if tag == FORMAT_EXTENSIBLE {
        tag = u16_at(format, 24).ok_or("the WAVE file's extensible fmt chunk is cut short")?;
    }
    let float = match (tag, bits) {
        (FORMAT_PCM, 8 | 16 | 24 | 32) => false,
        (FORMAT_FLOAT, 32) => true,
        _ => return Err("the WAVE file holds neither 8, 16, 24 or 32-bit PCM nor 32-bit float samples"),
    };
    if channels == 0 || !(1000..=384_000).contains(&rate) {
        return Err("the WAVE file names no channel or a rate outside 1000 to 384000 Hz");
    }
    let wave = Wave { channels, rate, bits, float, data };
    if wave.frames() == 0 {
        return Err("the WAVE file holds no sample");
    }
    Ok(wave)
}

impl Wave<'_> {
    pub fn frames(&self) -> usize {
        self.data.len() / (usize::from(self.bits / 8) * usize::from(self.channels))
    }

    fn sample(&self, frame: usize, channel: u16) -> f32 {
        let width = usize::from(self.bits / 8);
        let at = (frame * usize::from(self.channels) + usize::from(channel.min(self.channels - 1))) * width;
        let bytes = &self.data[at..at + width];
        match (self.float, width) {
            (true, _) => f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            (false, 1) => (f32::from(bytes[0]) - 128.0) / 128.0,
            (false, 2) => f32::from(i16::from_le_bytes([bytes[0], bytes[1]])) / 32768.0,
            (false, 3) => (i32::from_le_bytes([0, bytes[0], bytes[1], bytes[2]]) >> 8) as f32 / 8_388_608.0,
            (false, _) => i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32 / 2_147_483_648.0,
        }
    }

    /// The left and right samples at `position` frames, the two frames around it blended; `next` is the frame after
    /// the last one (the first again for a loop).
    pub fn stereo(&self, position: f64, next: usize) -> [f32; 2] {
        let frames = self.frames();
        let first = (position as usize).min(frames - 1);
        let second = if first + 1 < frames { first + 1 } else { next.min(frames - 1) };
        let blend = (position - first as f64) as f32;
        [0, 1].map(|channel| {
            let (a, b) = (self.sample(first, channel), self.sample(second, channel));
            a + (b - a) * blend
        })
    }
}

/// A sound's own copy of a file's samples.
#[derive(Debug)]
pub struct Sound {
    channels: u16,
    rate: u32,
    bits: u16,
    float: bool,
    data: Box<[u8]>,
}

impl Sound {
    /// Copies the samples of `wave`; fails when the memory for them cannot be had.
    pub fn copy(wave: &Wave) -> Result<Self, &'static str> {
        let mut data = Vec::new();
        data.try_reserve_exact(wave.data.len()).map_err(|_| "not enough memory for the sound")?;
        data.extend_from_slice(wave.data);
        Ok(Self { channels: wave.channels, rate: wave.rate, bits: wave.bits, float: wave.float, data: data.into_boxed_slice() })
    }

    pub fn wave(&self) -> Wave<'_> {
        Wave { channels: self.channels, rate: self.rate, bits: self.bits, float: self.float, data: &self.data }
    }
}

#[cfg(test)]
pub(crate) fn wav(channels: u16, rate: u32, bits: u16, tag: u16, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&tag.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * u32::from(channels) * u32::from(bits / 8)).to_le_bytes());
    out.extend_from_slice(&(channels * bits / 8).to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(b"LIST\x03\x00\x00\x00abc\x00data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mono_16_bit_file_plays_on_both_sides_between_its_frames() {
        let samples: Vec<u8> = [0i16, 16384, -16384, 32767].iter().flat_map(|sample| sample.to_le_bytes()).collect();
        let file = wav(1, 24_000, 16, FORMAT_PCM, &samples);
        let sound = Sound::copy(&parse(&file).unwrap()).unwrap();
        let wave = sound.wave();
        assert_eq!((wave.channels, wave.rate, wave.frames(), wave.data.len()), (1, 24_000, 4, 8), "the sound keeps the file's own samples");
        assert_eq!(wave.stereo(0.5, 0), [0.25, 0.25]);
        assert_eq!(wave.stereo(1.0, 0), [0.5, 0.5]);
        assert_eq!(wave.stereo(3.5, 0), [0.49998474, 0.49998474], "a loop blends the last frame into the first");
    }

    #[test]
    fn stereo_float_and_8_bit_samples_read_as_the_file_holds_them() {
        let samples: Vec<u8> = [0.5f32, -0.25].iter().flat_map(|sample| sample.to_le_bytes()).collect();
        let file = wav(2, 48_000, 32, FORMAT_FLOAT, &samples);
        assert_eq!(parse(&file).unwrap().stereo(0.0, 0), [0.5, -0.25]);
        let file = wav(1, 8_000, 8, FORMAT_PCM, &[192, 64]);
        assert_eq!([0.0, 1.0].map(|at| parse(&file).unwrap().stereo(at, 1)), [[0.5, 0.5], [-0.5, -0.5]]);
    }

    #[test]
    fn an_extensible_file_reads_its_format_from_the_sub_format() {
        let mut file = b"RIFF\0\0\0\0WAVEfmt \x28\0\0\0".to_vec();
        file.extend_from_slice(&[0xfe, 0xff, 1, 0, 0x80, 0xbb, 0, 0, 0, 0, 0, 0, 4, 0, 32, 0, 22, 0, 32, 0, 0, 0, 0, 0, 3, 0]);
        file.extend_from_slice(&[0; 14]);
        file.extend_from_slice(b"data\x04\0\0\0");
        file.extend_from_slice(&0.75f32.to_le_bytes());
        let wave = parse(&file).unwrap();
        assert!(wave.float);
        assert_eq!(wave.stereo(0.0, 0), [0.75, 0.75]);
    }

    #[test]
    fn files_that_are_no_playable_wave_are_refused() {
        assert!(parse(b"RIFF\0\0\0\0AVI ").is_err());
        assert!(parse(&wav(1, 44_100, 12, FORMAT_PCM, &[0; 4])).is_err());
        assert!(parse(&wav(0, 44_100, 16, FORMAT_PCM, &[0; 4])).is_err());
        assert!(parse(&wav(1, 44_100, 16, FORMAT_PCM, &[])).is_err());
        assert!(parse(&wav(1, 44_100, 64, FORMAT_FLOAT, &[0; 8])).is_err());
    }

    #[test]
    fn a_chunk_length_near_the_word_limit_ends_the_reading() {
        for length in [0xffff_fff7u32, 0xffff_fff8, u32::MAX] {
            let mut file = wav(1, 8_000, 8, FORMAT_PCM, &[128; 4]);
            file.extend_from_slice(b"junk");
            file.extend_from_slice(&length.to_le_bytes());
            file.extend_from_slice(&[0; 16]);
            assert!(matches!(parse(&file), Ok(_) | Err("a chunk of the WAVE file names a length past any file")), "{length:#x}");
        }
    }
}
