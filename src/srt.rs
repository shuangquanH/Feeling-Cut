use crate::model::{SubtitleCue, MIN_SUBTITLE_DUR};

fn parse_time(s: &str) -> Option<f64> {
    let s = s.trim().replace(',', ".");
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h: f64 = parts[0].parse().ok()?;
    let m: f64 = parts[1].parse().ok()?;
    let sec: f64 = parts[2].parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + sec)
}

fn fmt_srt_time(sec: f64) -> String {
    let ms = (sec.max(0.0) * 1000.0).round() as u64;
    let milli = ms % 1000;
    let s = (ms / 1000) % 60;
    let m = (ms / 60000) % 60;
    let h = ms / 3600000;
    format!("{h:02}:{m:02}:{s:02},{milli:03}")
}

/// Parse SRT content into cues (ids set to 0; caller assigns real ids).
pub fn parse_srt(content: &str) -> Vec<SubtitleCue> {
    let content = content.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let mut cues = Vec::new();
    let mut lines = content.lines().peekable();
    while let Some(line) = lines.next() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        // Optional numeric index line.
        let mut time_line = line;
        if !line.contains("-->") {
            match lines.next() {
                Some(next) => time_line = next.trim(),
                None => break,
            }
        }
        let Some((a, b)) = time_line.split_once("-->") else {
            // Skip unexpected block.
            while let Some(l) = lines.peek() {
                if l.trim().is_empty() {
                    break;
                }
                lines.next();
            }
            continue;
        };
        let start = parse_time(a.split_whitespace().next().unwrap_or(""));
        let end = parse_time(b.split_whitespace().next().unwrap_or(""));
        let (Some(start), Some(end)) = (start, end) else {
            // Malformed timestamp: skip this cue's text lines up to the next blank line so the following cue is not swallowed.
            while let Some(l) = lines.peek() {
                if l.trim().is_empty() {
                    lines.next();
                    break;
                }
                lines.next();
            }
            continue;
        };
        let mut text_lines: Vec<String> = Vec::new();
        while let Some(l) = lines.peek() {
            if l.trim().is_empty() {
                lines.next();
                break;
            }
            text_lines.push(lines.next().unwrap().trim_end().to_string());
        }
        // Subtitle cues are single-line: join wrapped SRT lines with spaces.
        let text: String = text_lines
            .iter()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if text.is_empty() || end <= start + 0.01 {
            continue;
        }
        cues.push(SubtitleCue { id: 0, start, end: end.max(start + MIN_SUBTITLE_DUR), text, position: None });
    }
    cues.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
    cues
}

pub fn format_srt(cues: &[SubtitleCue]) -> String {
    let mut sorted: Vec<&SubtitleCue> = cues.iter().filter(|c| !crate::util::single_line(&c.text).is_empty()).collect();
    sorted.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
    let mut out = String::new();
    for (i, c) in sorted.iter().enumerate() {
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            i + 1,
            fmt_srt_time(c.start),
            fmt_srt_time(c.end.max(c.start + 0.01)),
            crate::util::single_line(&c.text)
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srt_roundtrip() {
        let src = "1\n00:00:01,500 --> 00:00:04,000\n第一行\n第二行\n\n2\n00:00:05.000 --> 00:00:06.250\nHello, world!\n";
        let cues = parse_srt(src);
        assert_eq!(cues.len(), 2);
        assert!((cues[0].start - 1.5).abs() < 1e-6);
        assert!((cues[0].end - 4.0).abs() < 1e-6);
        assert_eq!(cues[0].text, "第一行 第二行");
        assert_eq!(cues[1].text, "Hello, world!");
        let out = format_srt(&cues);
        let again = parse_srt(&out);
        assert_eq!(again.len(), 2);
        assert_eq!(again[1].start, 5.0);
    }
}
