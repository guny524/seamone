use hound::{SampleFormat, WavReader, WavSpec};
use seamone_asr::SAMPLE_RATE_HZ;
use std::{error::Error, io::Read};

pub(super) fn validate_format(spec: WavSpec) -> Result<(), Box<dyn Error>> {
    let expected = WavSpec {
        channels: 1,
        sample_rate: SAMPLE_RATE_HZ,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    if spec != expected {
        return Err("expected a 16 kHz mono PCM16 WAV".into());
    }
    Ok(())
}

pub(super) fn read_samples(mut wave: WavReader<impl Read>) -> Result<Vec<f32>, Box<dyn Error>> {
    validate_format(wave.spec())?;
    Ok(wave
        .samples::<i16>()
        .map(|sample| sample.map(|v| f32::from(v) / 32_768.0))
        .collect::<Result<Vec<_>, _>>()?)
}
