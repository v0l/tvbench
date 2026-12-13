use std::sync::Arc;
use std::time::Duration;

use ffmpeg_next as ffmpeg;
use lumina_video_core::media_backend::{
    DecodedVideo, DecoderOptions, MediaError, Packet, RawCodec, RawVideoDecoder, RawVideoSpec,
    Receive, StreamInfo, VideoDecode, VideoDecoderProvider, ticks_to_duration,
};
use lumina_video_core::video::{CpuFrame, DecodedFrame, PixelFormat, Plane};

pub struct Nv12Software {
    inner: Arc<dyn VideoDecoderProvider>,
}

impl Nv12Software {
    pub fn wrapping(inner: Arc<dyn VideoDecoderProvider>) -> Nv12Software {
        Nv12Software { inner }
    }
}

fn decoder_for(stream: &StreamInfo) -> Result<ffmpeg::Codec, String> {
    ffmpeg::init().map_err(|e| format!("FFmpeg init failed: {e}"))?;
    ffmpeg::decoder::find_by_name(&stream.codec)
        .ok_or_else(|| format!("no software decoder for {}", stream.codec))
}

impl VideoDecoderProvider for Nv12Software {
    fn name(&self) -> &str {
        "ffmpeg-software"
    }

    fn supports(&self, stream: &StreamInfo) -> Result<(), String> {
        decoder_for(stream).map(|_| ())
    }

    fn supports_raw(&self, codec: RawCodec) -> Result<(), String> {
        self.inner.supports_raw(codec)
    }

    fn open_raw(&self, spec: &RawVideoSpec) -> Result<RawVideoDecoder, MediaError> {
        self.inner.open_raw(spec)
    }

    fn open(
        &self,
        stream: &StreamInfo,
        options: DecoderOptions,
    ) -> Result<Box<dyn VideoDecode>, MediaError> {
        let codec = decoder_for(stream).map_err(MediaError::Unsupported)?;
        log::info!(
            "software decoder open: {} {}x{}, {} bit, 10 bit planes {}",
            stream.codec,
            stream.width,
            stream.height,
            stream.bit_depth.unwrap_or(8),
            if crate::gpu_device::ten_bit_planes() { "native" } else { "narrowed to 8 bit" }
        );
        let mut context = ffmpeg::codec::context::Context::new_with_codec(codec);
        if !stream.extradata.is_empty() {
            context.set_extradata(Some(&stream.extradata));
        }
        let mut threading = ffmpeg::threading::Config::kind(ffmpeg::threading::Type::Frame);
        threading.count = options.threads.max(1);
        context.set_threading(threading);
        let decoder = context
            .decoder()
            .video()
            .map_err(|e| MediaError::Open(format!("open decoder: {e}")))?;
        Ok(Box::new(Nv12Decode {
            decoder,
            scaler: None,
            time_base: stream.time_base,
        }))
    }
}

struct Nv12Decode {
    decoder: ffmpeg::decoder::Video,
    scaler: Option<ffmpeg::software::scaling::Context>,
    time_base: (i32, i32),
}

#[allow(unsafe_code)]
unsafe impl Send for Nv12Decode {}

pub fn copy_planes(frame: &ffmpeg::frame::Video, format: PixelFormat) -> CpuFrame {
    let count = format.num_planes();
    let planes = (0..count)
        .map(|i| {
            let stride = frame.stride(i);
            let rows = frame.plane_height(i) as usize;
            let row_bytes = match format {
                PixelFormat::Nv12 if i == 1 => frame.plane_width(i) as usize * 2,
                PixelFormat::P010 if i == 1 => frame.plane_width(i) as usize * 4,
                PixelFormat::P010 => frame.plane_width(i) as usize * 2,
                _ => frame.plane_width(i) as usize,
            };
            let data = frame.data(i);
            let mut out = Vec::with_capacity(row_bytes * rows);
            for y in 0..rows {
                if let Some(row) = data.get(y * stride..y * stride + row_bytes) {
                    out.extend_from_slice(row);
                }
            }
            Plane {
                data: out,
                stride: row_bytes,
            }
        })
        .collect();
    CpuFrame::new(format, frame.width(), frame.height(), planes)
}

pub fn target_for(
    src: ffmpeg::format::Pixel,
    ten_bit_planes: bool,
) -> (ffmpeg::format::Pixel, PixelFormat) {
    use ffmpeg::format::Pixel;
    match src {
        Pixel::YUV420P10LE
        | Pixel::YUV422P10LE
        | Pixel::YUV444P10LE
        | Pixel::YUV420P12LE
        | Pixel::P010LE
            if ten_bit_planes =>
        {
            (Pixel::P010LE, PixelFormat::P010)
        }
        _ => (Pixel::NV12, PixelFormat::Nv12),
    }
}

impl Nv12Decode {
    fn convert(&mut self, frame: &ffmpeg::frame::Video) -> Result<CpuFrame, MediaError> {
        use ffmpeg::format::Pixel;
        match frame.format() {
            Pixel::NV12 => return Ok(copy_planes(frame, PixelFormat::Nv12)),
            Pixel::YUV420P => return Ok(copy_planes(frame, PixelFormat::Yuv420p)),
            Pixel::P010LE if crate::gpu_device::ten_bit_planes() => {
                return Ok(copy_planes(frame, PixelFormat::P010));
            }
            _ => {}
        }
        let (src, w, h) = (frame.format(), frame.width(), frame.height());
        let (target, out_format) = target_for(src, crate::gpu_device::ten_bit_planes());
        let stale = self.scaler.as_ref().is_none_or(|s| {
            let i = s.input();
            i.format != src || i.width != w || i.height != h || s.output().format != target
        });
        if stale {
            self.scaler = Some(
                ffmpeg::software::scaling::Context::get(
                    src,
                    w,
                    h,
                    target,
                    w,
                    h,
                    ffmpeg::software::scaling::Flags::BILINEAR,
                )
                .map_err(|e| MediaError::Decode(format!("scaler: {e}")))?,
            );
        }
        let Some(scaler) = self.scaler.as_mut() else {
            return Err(MediaError::Decode("scaler missing".into()));
        };
        let mut out = ffmpeg::frame::Video::empty();
        scaler
            .run(frame, &mut out)
            .map_err(|e| MediaError::Decode(format!("scale: {e}")))?;
        Ok(copy_planes(&out, out_format))
    }
}

impl VideoDecode for Nv12Decode {
    fn send(&mut self, packet: &Packet) -> Result<(), MediaError> {
        let mut p = ffmpeg::Packet::copy(packet.bytes());
        p.set_pts(packet.pts);
        p.set_dts(packet.dts);
        if packet.keyframe {
            p.set_flags(ffmpeg::codec::packet::Flags::KEY);
        }
        self.decoder
            .send_packet(&p)
            .map_err(|e| MediaError::Decode(format!("send packet: {e}")))
    }

    fn drain(&mut self) {
        self.decoder.send_eof().ok();
    }

    fn receive(&mut self) -> Result<Receive<DecodedVideo>, MediaError> {
        let mut frame = ffmpeg::frame::Video::empty();
        match self.decoder.receive_frame(&mut frame) {
            Ok(()) => {
                let ts = frame.timestamp().or(frame.pts()).unwrap_or(0);
                let pts = ticks_to_duration(ts, self.time_base).unwrap_or(Duration::ZERO);
                Ok(Receive::Item(DecodedVideo {
                    pts,
                    frame: DecodedFrame::Cpu(self.convert(&frame)?),
                    side: Default::default(),
                }))
            }
            Err(ffmpeg::Error::Eof) => Ok(Receive::Finished),
            Err(ffmpeg::Error::Other { errno }) if errno == ffmpeg::error::EAGAIN => {
                Ok(Receive::NeedInput)
            }
            Err(e) => Err(MediaError::Decode(format!("decode: {e}"))),
        }
    }

    fn flush(&mut self) {
        self.decoder.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ffmpeg::format::Pixel;

    #[test]
    fn ten_bit_video_becomes_p010_only_when_the_gpu_has_sixteen_bit_planes() {
        assert_eq!(target_for(Pixel::YUV420P10LE, true), (Pixel::P010LE, PixelFormat::P010));
        assert_eq!(target_for(Pixel::YUV420P10LE, false), (Pixel::NV12, PixelFormat::Nv12));
        assert_eq!(target_for(Pixel::P010LE, false), (Pixel::NV12, PixelFormat::Nv12));
        assert_eq!(target_for(Pixel::YUV420P, true), (Pixel::NV12, PixelFormat::Nv12));
    }
}
