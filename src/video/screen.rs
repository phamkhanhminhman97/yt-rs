//! The video's picture on the GPU (yt-rs): the decoder's memory read there as it is, turned into
//! colours by a shader, into a texture egui draws like any other.

use std::collections::VecDeque;
use std::ffi::{c_int, c_void};
use std::sync::Arc;

use eframe::glow::{self, HasContext as _};
use objc2_io_surface::IOSurfaceRef;

use super::hard::Surface;

#[link(name = "OpenGL", kind = "framework")]
unsafe extern "C" {
    fn CGLGetCurrentContext() -> *mut c_void;
    #[allow(clippy::too_many_arguments)]
    fn CGLTexImageIOSurface2D(context: *mut c_void, target: u32, internal: u32, width: c_int, height: c_int, format: u32, kind: u32, surface: *const IOSurfaceRef, plane: u32) -> c_int;
}

const VERTEX: &str = "#version 150
void main() {
  // One triangle over all of it.
  gl_Position = vec4(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0, 0.0, 1.0);
}
";

/// The sums `ToRgb` does. The first row of both the picture and the texture is its top one.
/// A colour sits level with the left one of the two pixels it's for, halfway between their rows.
const FRAGMENT: &str = "#version 150
uniform sampler2DRect u_light;
uniform sampler2DRect u_color;
uniform vec2 u_y;
uniform vec4 u_c;
out vec4 frag_color;
void main() {
  float y = (texture(u_light, gl_FragCoord.xy).r - u_y.x) * u_y.y;
  vec2 c = texture(u_color, gl_FragCoord.xy * 0.5 + vec2(0.25, 0.0)).rg - 128.0 / 255.0;
  frag_color = vec4(y + u_c.x * c.y, y - u_c.y * c.x - u_c.z * c.y, y + u_c.w * c.x, 1.0);
}
";

pub struct Screen {
    gl: Arc<glow::Context>,
    program: glow::Program,
    vao: glow::VertexArray,
    fbo: glow::Framebuffer,
    /// The picture's light and colour, where the decoder left them.
    planes: [glow::Texture; 2],
    /// What egui draws.
    out: glow::Texture,
    id: egui::TextureId,
    size: [usize; 2],
    uniforms: [Option<glow::UniformLocation>; 4],
    /// The last two: the GPU may still be reading them.
    held: VecDeque<Surface>,
}

impl Screen {
    /// `None` when the window isn't drawn with an OpenGL that can: pictures go through the
    /// CPU then.
    pub fn new(frame: &mut eframe::Frame) -> Option<Self> {
        let gl = frame.gl()?.clone();
        // SAFETY: called while the window's context is current, as in all of `ui`.
        let made = unsafe { Self::build(&gl) };
        let (program, vao, fbo, planes, out) = made.map_err(|e| log::warn!("video: pictures go through the CPU: {e}")).ok()?;
        let uniforms = ["u_light", "u_color", "u_y", "u_c"].map(|name| unsafe { gl.get_uniform_location(program, name) });
        let id = frame.register_native_glow_texture(out);
        Some(Self { gl, program, vao, fbo, planes, out, id, size: [0, 0], uniforms, held: VecDeque::new() })
    }

    #[allow(clippy::type_complexity)]
    unsafe fn build(gl: &glow::Context) -> Result<(glow::Program, glow::VertexArray, glow::Framebuffer, [glow::Texture; 2], glow::Texture), String> {
        unsafe {
            let program = gl.create_program()?;
            for (kind, source) in [(glow::VERTEX_SHADER, VERTEX), (glow::FRAGMENT_SHADER, FRAGMENT)] {
                let shader = gl.create_shader(kind)?;
                gl.shader_source(shader, source);
                gl.compile_shader(shader);
                if !gl.get_shader_compile_status(shader) {
                    return Err(gl.get_shader_info_log(shader));
                }
                gl.attach_shader(program, shader);
                // Kept by the program from here on.
                gl.delete_shader(shader);
            }
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                return Err(gl.get_program_info_log(program));
            }
            let texture = |target| {
                let texture = gl.create_texture()?;
                gl.bind_texture(target, Some(texture));
                for (key, value) in [(glow::TEXTURE_MIN_FILTER, glow::LINEAR), (glow::TEXTURE_MAG_FILTER, glow::LINEAR), (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] {
                    gl.tex_parameter_i32(target, key, value as i32);
                }
                gl.bind_texture(target, None);
                Ok::<_, String>(texture)
            };
            Ok((program, gl.create_vertex_array()?, gl.create_framebuffer()?, [texture(glow::TEXTURE_RECTANGLE)?, texture(glow::TEXTURE_RECTANGLE)?], texture(glow::TEXTURE_2D)?))
        }
    }

    /// Puts `picture` in the texture, and says which that is. `None` if it couldn't be read.
    pub fn show(&mut self, picture: Surface) -> Option<(egui::TextureId, [usize; 2])> {
        let surface = picture.io_surface()?;
        let size = picture.size();
        // SAFETY: called while the window's context is current. `picture` is held while the GPU
        // may read it. What egui doesn't set for itself before it draws is put back.
        let drawn = unsafe {
            if size != self.size {
                self.resize(size);
            }
            self.draw(&surface, &picture)
        };
        if self.held.len() > 1 {
            self.held.pop_front();
        }
        self.held.push_back(picture);
        drawn.then_some((self.id, size))
    }

    /// Lets go of the picture's memory while there's no video.
    pub fn rest(&mut self) {
        if self.size != [1, 1] {
            // SAFETY: as in `show`.
            unsafe { self.resize([1, 1]) };
            self.held.clear();
        }
    }

    unsafe fn resize(&mut self, size: [usize; 2]) {
        let gl = &self.gl;
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(self.out));
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, size[0] as i32, size[1] as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
        self.size = size;
    }

    unsafe fn draw(&self, surface: &IOSurfaceRef, picture: &Surface) -> bool {
        let gl = &self.gl;
        let to = picture.colors().to_rgb();
        let part = |x: i32| x as f32 / 65536.0;
        unsafe {
            let context = CGLGetCurrentContext();
            let mut read = true;
            for (i, (internal, format)) in [(glow::R8, glow::RED), (glow::RG8, glow::RG)].into_iter().enumerate() {
                gl.active_texture(glow::TEXTURE0 + i as u32);
                gl.bind_texture(glow::TEXTURE_RECTANGLE, Some(self.planes[i]));
                let (w, h) = (surface.width_of_plane(i), surface.height_of_plane(i));
                read &= CGLTexImageIOSurface2D(context, glow::TEXTURE_RECTANGLE, internal, w as c_int, h as c_int, format, glow::UNSIGNED_BYTE, surface, i as u32) == 0;
            }
            if read {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(self.out), 0);
                read = gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
            }
            if read {
                gl.disable(glow::SCISSOR_TEST);
                gl.disable(glow::BLEND);
                gl.color_mask(true, true, true, true);
                gl.viewport(0, 0, self.size[0] as i32, self.size[1] as i32);
                gl.use_program(Some(self.program));
                gl.uniform_1_i32(self.uniforms[0].as_ref(), 0);
                gl.uniform_1_i32(self.uniforms[1].as_ref(), 1);
                gl.uniform_2_f32(self.uniforms[2].as_ref(), to.black as f32 / 255.0, part(to.y));
                gl.uniform_4_f32(self.uniforms[3].as_ref(), part(to.rv), part(to.gu), part(to.gv), part(to.bu));
                gl.bind_vertex_array(Some(self.vao));
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
                gl.bind_vertex_array(None);
                gl.use_program(None);
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            for i in [1, 0] {
                gl.active_texture(glow::TEXTURE0 + i);
                gl.bind_texture(glow::TEXTURE_RECTANGLE, None);
            }
            read
        }
    }
}
