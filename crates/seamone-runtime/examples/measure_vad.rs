mod wav;

use hound::WavReader;
use seamone_asr::{audio_ms, speech::Detector};
use std::{
    env,
    error::Error,
    fs,
    io::{self, Write},
    ops::Range,
    path::Path,
    time::Instant,
};
use wav::read_samples;

fn parse_regions(input: &str, sample_count: usize) -> Result<Vec<Range<usize>>, String> {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut regions = Vec::new();
    let mut previous_end = 0;
    for (index, line) in input.lines().enumerate() {
        let mut fields = line.split_whitespace().map(str::parse::<usize>);
        let number = index + 1;
        let (Some(Ok(start)), Some(Ok(end)), None) = (fields.next(), fields.next(), fields.next())
        else {
            return Err(format!("line {number}: expected two sample indices"));
        };
        if start < previous_end || start >= end || end > sample_count {
            return Err(format!(
                "line {number}: expected {previous_end} <= start < end <= {sample_count}"
            ));
        }
        regions.push(start..end);
        previous_end = end;
    }
    if regions.is_empty() {
        return Err("expected at least one reference region".into());
    }
    Ok(regions)
}

fn report_coverage(
    output: &mut impl Write,
    regions: &[Range<usize>],
    spans: &[Range<usize>],
) -> io::Result<()> {
    let mut remaining = spans;
    let mut reference = 0;
    let mut kept = 0;
    let mut full = 0;
    let mut missed = 0;
    for region in regions {
        while remaining
            .first()
            .is_some_and(|span| span.end <= region.start)
        {
            remaining = &remaining[1..];
        }
        let retained = remaining
            .iter()
            .take_while(|span| span.start < region.end)
            .map(|span| span.end.min(region.end) - span.start.max(region.start))
            .sum::<usize>();
        reference += region.len();
        kept += retained;
        full += usize::from(retained == region.len());
        missed += usize::from(retained == 0);
        writeln!(
            output,
            "region_start={} region_end={} kept_samples={retained}",
            region.start, region.end
        )?;
    }
    let count = regions.len();
    let partial = count - full - missed;
    writeln!(
        output,
        "regions={count} full={full} partial={partial} missed={missed} \
         reference_samples={reference} kept_samples={kept}"
    )
}

fn main() -> Result<(), Box<dyn Error>> {
    let paths: Vec<_> = env::args().skip(1).collect();
    let (model, recording, labels) = match paths.as_slice() {
        [model, recording] => (model, recording, None),
        [model, recording, flag, file] if flag == "--regions" => (model, recording, Some(file)),
        _ => return Err("usage: measure_vad SILERO.onnx RECORDING.wav [--regions FILE]".into()),
    };
    let samples = read_samples(WavReader::open(recording)?)?;
    let regions = match labels {
        Some(file) => Some(parse_regions(&fs::read_to_string(file)?, samples.len())?),
        None => None,
    };
    let mut detector = Detector::load(Path::new(model))?;
    let start = Instant::now();
    let spans = detector.ranges(&samples)?;
    let elapsed = start.elapsed();
    let selected = spans.iter().map(ExactSizeIterator::len).sum::<usize>();
    println!(
        "input_samples={} selected_samples={selected} input_ms={} selected_ms={} spans={} vad_us={}",
        samples.len(),
        audio_ms(samples.len()),
        audio_ms(selected),
        spans.len(),
        elapsed.as_micros()
    );
    for span in &spans {
        println!("start_sample={} end_sample={}", span.start, span.end);
    }
    if let Some(regions) = regions {
        report_coverage(&mut io::stdout().lock(), &regions, &spans)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hound::{SampleFormat, WavSpec, WavWriter};
    use std::io::Cursor;

    #[test]
    fn counts_samples_across_gaps_and_shared_boundaries_without_padding() {
        let regions = parse_regions("0 5\r\n5 9\r\n9 16\r\n16 21\r\n", 23).unwrap();
        let mut output = Vec::new();
        report_coverage(&mut output, &regions, &[0..2, 3..9, 16..23]).unwrap();
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "region_start=0 region_end=5 kept_samples=4\n\
             region_start=5 region_end=9 kept_samples=4\n\
             region_start=9 region_end=16 kept_samples=0\n\
             region_start=16 region_end=21 kept_samples=5\n\
             regions=4 full=2 partial=1 missed=1 reference_samples=21 kept_samples=13\n"
        );
    }

    #[test]
    fn marks_every_region_missed_when_the_detector_selects_nothing() {
        let regions = parse_regions("1 2\n2 3", 3).unwrap();
        let mut output = Vec::new();
        report_coverage(&mut output, &regions, &[]).unwrap();
        assert!(
            String::from_utf8(output).unwrap().ends_with(
                "regions=2 full=0 partial=0 missed=2 reference_samples=2 kept_samples=0\n"
            )
        );
    }

    #[test]
    fn accepts_a_single_utf8_bom_only_at_the_start_of_the_file() {
        let input = "\u{feff}0 1\r\n1 3\r\n";
        assert_eq!(parse_regions(input, 3).unwrap(), [0..1, 1..3]);
        assert!(parse_regions("\u{feff}\u{feff}0 1", 3).is_err());
        assert!(parse_regions("0 1\n\u{feff}1 3", 3).is_err());
    }

    #[test]
    fn rejects_ambiguous_or_out_of_bounds_regions() {
        for input in [
            "", "\n", "a 2", "-1 2", "1", "1 2 3", "0 0", "3 2", "1 4", "0 2\n1 3", "2 3\n0 1",
        ] {
            assert!(parse_regions(input, 3).is_err(), "{input:?}");
        }
        assert!(
            parse_regions("0 1\n1 2\n\n2 3", 3)
                .unwrap_err()
                .contains("line 3")
        );
    }

    fn wave(channels: u16, sample_rate: u32) -> WavReader<Cursor<Vec<u8>>> {
        let spec = WavSpec {
            channels,
            sample_rate,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let mut output = Cursor::new(Vec::new());
        let mut writer = WavWriter::new(&mut output, spec).unwrap();
        for sample in [0_i16, i16::MIN, 0, 16_384] {
            writer.write_sample(sample).unwrap();
        }
        writer.finalize().unwrap();
        output.set_position(0);
        WavReader::new(output).unwrap()
    }

    #[test]
    fn preserves_signed_mono_samples_on_the_recording_clock() {
        assert_eq!(
            read_samples(wave(1, 16_000)).unwrap(),
            [0.0, -1.0, 0.0, 0.5]
        );
    }

    #[test]
    fn rejects_a_silent_first_channel_and_a_different_sample_clock() {
        assert!(read_samples(wave(2, 16_000)).is_err());
        assert!(read_samples(wave(1, 8_000)).is_err());
    }
}
