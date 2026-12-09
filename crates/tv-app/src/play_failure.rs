const NO_VIDEO: &str = "The stream sent no video. Check the source and try again.";

fn after<'a>(text: &'a str, marker: &str) -> &'a str {
    text.split_once(marker).map_or(text, |(_, rest)| rest)
}

pub fn plain(raw: &str) -> String {
    let last = after(raw, "CPU copy: ");
    let last = after(last, "Decoder initialization failed: ");
    let last = last.trim().trim_end_matches('.');
    if last.contains("Could not determine video dimensions") {
        return NO_VIDEO.to_string();
    }
    if last.contains("not-negotiated") || last.contains("not negotiated") {
        return "The video decoder could not start for this file.".to_string();
    }
    if last.contains("vapostproc is not available") {
        return "Frames are copied through the CPU on this machine, so 4K may stutter.".to_string();
    }
    last.to_string()
}

pub fn cannot_play(raw: &str) -> String {
    format!("Cannot play: {}", plain(raw))
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL: &str = "Decoder initialization failed: Both pipelines failed. Zero-copy: Decoder initialization failed: vapostproc is not available (the VA driver may be hidden from GStreamer): NVIDIA NVDEC decoders are present but they output CUDA memory, not DMABuf; using NVDEC with CPU download. CPU copy: Decoder initialization failed: Could not determine video dimensions";

    #[test]
    fn the_real_live_channel_failure_reads_as_a_plain_sentence() {
        let text = cannot_play(REAL);
        assert_eq!(
            text,
            "Cannot play: The stream sent no video. Check the source and try again."
        );
        assert!(!text.contains("vapostproc") && !text.contains("NVDEC"));
    }

    #[test]
    fn the_cpu_copy_note_alone_is_plain_and_has_no_element_names() {
        let text = plain(
            "vapostproc is not available (the VA driver may be hidden from GStreamer): NVIDIA NVDEC decoders are present",
        );
        assert!(
            !text.contains("vapostproc") && !text.contains("NVDEC"),
            "{text}"
        );
        assert!(text.contains("CPU"));
    }

    #[test]
    fn an_unknown_failure_keeps_its_own_text() {
        assert_eq!(plain("Not found"), "Not found");
    }
}
