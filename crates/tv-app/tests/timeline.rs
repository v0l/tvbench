use std::time::{Duration, Instant};

use tv_app::lumina_player::LuminaPlayer;
use tv_app::player::{Player, PlayerEvent};
use tv_core::media::MediaId;
use tv_core::provider::{Ctx, PageRequest, Provider};
use tv_providers::jellyfin::Jellyfin;
use tv_render::{Gpu, SCENE_FORMAT};

const FPS: f64 = 25.0;
const FRAME: f64 = 1.0 / FPS;
const TOLERANCE: f64 = 2.0 * FRAME + 0.02;

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn server() -> Option<Jellyfin> {
    let url = env("TVBENCH_JELLYFIN_URL")?;
    let user = env("TVBENCH_JELLYFIN_USER")?;
    let pw = env("TVBENCH_JELLYFIN_PASSWORD")?;
    let j = Jellyfin::new("jf", "Jellyfin test", &url, "tvbench-test-timeline");
    j.login(&user, &pw).expect("login against the test server");
    Some(j)
}

fn movie(j: &Jellyfin) -> MediaId {
    let page = pollster::block_on(Provider::browse(j).unwrap().row_items(
        &Ctx::default(),
        "movies",
        PageRequest::first(50),
    ))
    .unwrap();
    page.items
        .into_iter()
        .find(|i| i.title == "Test Pattern (2020)")
        .expect("test movie")
        .id
}

fn draw(gpu: &Gpu, p: &LuminaPlayer, w: u32, h: u32) -> Vec<u8> {
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: SCENE_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (w * h * 4) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        p.draw(&mut pass, w as f32, h as f32);
    }
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([enc.finish()]);
    let slice = buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();
    slice.get_mapped_range().unwrap().to_vec()
}

fn frame_number(data: &[u8], w: u32, h: u32) -> u64 {
    let scale_x = w as f32 / 1280.0;
    let scale_y = h as f32 / 720.0;
    let y = ((60.0 + 20.0) * scale_y) as u32;
    let mut n = 0u64;
    for bit in 0..16u32 {
        let x = ((bit * 40 + 20) as f32 * scale_x) as u32;
        let i = ((y * w + x) * 4) as usize;
        let lum = (data[i] as u32 + data[i + 1] as u32 + data[i + 2] as u32) / 3;
        if lum > 128 {
            n |= 1 << bit;
        }
    }
    n
}

struct Rig {
    gpu: std::sync::Arc<Gpu>,
    player: LuminaPlayer,
    last_position: f64,
}

impl Rig {
    fn new(gpu: std::sync::Arc<Gpu>) -> Rig {
        lumina_video_core::linux_video::set_audio_sink(Some("fakesink"));
        let player = LuminaPlayer::new(gpu.clone(), SCENE_FORMAT);
        Rig {
            gpu,
            player,
            last_position: 0.0,
        }
    }

    fn pump_for(&mut self, secs: f64) {
        let until = Instant::now() + Duration::from_secs_f64(secs);
        while Instant::now() < until {
            for e in self.player.poll() {
                if let PlayerEvent::Position(t) = e {
                    self.last_position = t;
                }
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    fn wait_position_near(&mut self, target: f64, within: f64, limit: f64) {
        let deadline = Instant::now() + Duration::from_secs_f64(limit);
        while Instant::now() < deadline {
            self.pump_for(0.2);
            if self.player.has_frame() && (self.last_position - target).abs() < within {
                return;
            }
        }
        panic!(
            "position never came near {target}, last {}",
            self.last_position
        );
    }

    fn picture_and_readout(&mut self) -> (f64, f64) {
        self.pump_for(1.0);
        let (w, h) = self.player.frame_size().expect("a frame");
        let mut readout = self.last_position;
        for e in self.player.poll() {
            if let PlayerEvent::Position(t) = e {
                readout = t;
                self.last_position = t;
            }
        }
        let n = frame_number(&draw(&self.gpu, &self.player, w, h), w, h);
        (n as f64 * FRAME, readout)
    }

    fn assert_in_sync(&mut self, label: &str) {
        let mut worst = f64::MAX;
        let mut seen = (0.0, 0.0);
        for _ in 0..6 {
            let (pic, read) = self.picture_and_readout();
            let d = (pic - read).abs();
            if d < worst {
                worst = d;
                seen = (pic, read);
            }
            if d <= TOLERANCE {
                return;
            }
        }
        panic!(
            "{label}: picture shows {:.2} s but the player reports {:.2} s (off by {:.2} s)",
            seen.0, seen.1, worst
        );
    }
}

#[test]
fn position_follows_the_picture_after_quality_switches_and_seeks() {
    let Some(gpu) = Gpu::headless().ok().map(std::sync::Arc::new) else {
        return;
    };
    let Some(j) = server() else {
        return;
    };
    let id = movie(&j);
    let ctx = Ctx::default();
    let q = Provider::quality(&j).unwrap();
    let mut rig = Rig::new(gpu);

    let (direct, _) = pollster::block_on(q.stream_with(&ctx, &id, "direct", 60)).unwrap();
    rig.player.start(&direct.url, 60).unwrap();
    rig.wait_position_near(62.0, 4.0, 60.0);
    rig.assert_in_sync("direct play at 60 s");

    let at = rig.last_position as u32;
    let (hls, _) = pollster::block_on(q.stream_with(&ctx, &id, "4", at)).unwrap();
    assert!(hls.url.contains("master.m3u8"), "{}", hls.url);
    rig.player.start(&hls.url, at).unwrap();
    rig.wait_position_near(at as f64 + 3.0, 6.0, 90.0);
    rig.assert_in_sync("after switching to the 4 Mbps transcode");

    rig.player.seek_to(200.0);
    rig.wait_position_near(202.0, 6.0, 90.0);
    rig.assert_in_sync("after a seek inside the transcode");

    let back = rig.last_position as u32;
    let (direct, _) = pollster::block_on(q.stream_with(&ctx, &id, "direct", back)).unwrap();
    rig.player.start(&direct.url, back).unwrap();
    rig.wait_position_near(back as f64 + 3.0, 6.0, 90.0);
    rig.assert_in_sync("after switching back to direct play");
}
