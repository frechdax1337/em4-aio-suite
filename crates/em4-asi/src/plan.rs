//! The transactional patch plan.
//!
//! A [`Plan`] is a list of byte-exact [`Write`]s (`rva`, bytes that must be
//! there now, bytes to put there) plus the gateway code the runtime installs
//! in its own memory. It is built completely, validated, and only then applied
//! by [`crate::txn`]; building never touches the game.
//!
//! What the writes do (all values derive from [`crate::geometry`]):
//!
//! * camera: the aspect float immediate becomes `width/height`;
//! * five CVar setters: `jmp` into the plugin's wrappers (the plugin forces
//!   resolution / windowed / focal after each successful assignment);
//! * centred UI (`KeepUIAspectRatio=1`): the GUI canvas constants, the mouse
//!   mapper, the root clip, a private 1/height constant and two chained stubs
//!   that offset the root element, so drawing, picking and clipping move
//!   together. Stretched UI changes none of these.

use crate::enforce::Enforcement;
use crate::error::{Error, Result};
use crate::geometry::{self, UiCanvas};
use crate::image::Image;
use crate::recognize::{Layout, SETTER_COUNT, SETTER_HEAD};
use crate::stubs;
use std::fmt::Write as _;

/// Size of one gateway slot in the runtime-allocated gateway block.
pub const GATEWAY_SLOT: usize = 16;

/// User-visible options after validation and resolution detection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub width: u32,
    pub height: u32,
    pub windowed: bool,
    pub keep_ui_aspect: bool,
    pub base_fov: u32,
}

/// Runtime addresses the plan has to encode but cannot know by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookTargets {
    /// Absolute addresses of the five `fastcall` wrappers, in setter order.
    pub entries: [u32; SETTER_COUNT],
    /// Absolute address of the gateway block (`SETTER_COUNT * GATEWAY_SLOT` bytes).
    pub gateway_va: u32,
}

/// Position of a write in the application order. Writes are applied by
/// dependency, not by address: whatever a redirect or detour will reach (data
/// constants, stub bodies, gateways) is in place before the first instruction
/// that can reach it is changed, so an interrupted plan never leaves a branch
/// into unwritten space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    /// Constants, immediates and stub bodies nothing branches into yet.
    Data,
    /// Instruction operands switched to new constants.
    Operand,
    /// A `call` retargeted into a stub.
    Redirect,
    /// Six-byte detours into the plugin (last: they activate the hooks).
    Detour,
}

/// One byte-exact edit of the game image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Write {
    pub stage: Stage,
    pub rva: u32,
    pub expected: Vec<u8>,
    pub replacement: Vec<u8>,
    pub what: String,
}

impl Write {
    pub fn len(&self) -> usize {
        self.replacement.len()
    }
    pub fn is_empty(&self) -> bool {
        self.replacement.is_empty()
    }
    fn end(&self) -> u32 {
        self.rva + self.replacement.len() as u32
    }
}

/// Complete, validated patch description.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub base: u32,
    pub settings: Settings,
    pub writes: Vec<Write>,
    pub gateway_va: u32,
    /// Code to place at `gateway_va` before any hook is installed.
    pub gateways: Vec<u8>,
    pub enforcement: Enforcement,
}

struct Builder<'a> {
    image: &'a Image,
    writes: Vec<Write>,
}

impl<'a> Builder<'a> {
    fn new(image: &'a Image) -> Self {
        Self {
            image,
            writes: Vec::new(),
        }
    }

    /// Adds a write whose `expected` bytes are read from the image. Writes that
    /// change nothing are dropped; an identical repeat is merged; any other
    /// overlap is a bug in the plan and rejected.
    fn put(&mut self, rva: u32, replacement: Vec<u8>, what: &str) -> Result<()> {
        self.put_stage(Stage::Data, rva, replacement, what)
    }

    fn put_stage(
        &mut self,
        stage: Stage,
        rva: u32,
        replacement: Vec<u8>,
        what: &str,
    ) -> Result<()> {
        let expected = self.image.slice(rva, replacement.len())?.to_vec();
        if expected == replacement {
            return Ok(());
        }
        let new = Write {
            stage,
            rva,
            expected,
            replacement,
            what: what.to_owned(),
        };
        for old in &self.writes {
            let overlap = new.rva < old.end() && old.rva < new.end();
            if overlap {
                if old.rva == new.rva && old.replacement == new.replacement {
                    return Ok(());
                }
                return Err(Error::plan(format!(
                    "overlapping writes: \"{}\" and \"{}\" at {:#010x}",
                    old.what,
                    new.what,
                    self.image.va(new.rva)
                )));
            }
        }
        self.writes.push(new);
        Ok(())
    }

    fn put_f32(&mut self, rva: u32, value: f32, what: &str) -> Result<()> {
        self.put(rva, value.to_bits().to_le_bytes().to_vec(), what)
    }
}

impl Plan {
    /// Builds the plan for `layout` and `settings`. Never writes anything.
    pub fn build(
        image: &Image,
        layout: &Layout,
        settings: &Settings,
        targets: &HookTargets,
    ) -> Result<Plan> {
        let mut b = Builder::new(image);
        b.put_f32(
            layout.camera_aspect,
            geometry::aspect(settings.width, settings.height),
            "camera aspect ratio",
        )?;
        if settings.keep_ui_aspect {
            plan_centered_ui(&mut b, layout, settings)?;
        }
        let gateways = plan_hooks(&mut b, layout, targets)?;
        let mut writes = b.writes;
        writes.sort_by_key(|w| (w.stage, w.rva));
        let plan = Plan {
            base: image.base(),
            settings: settings.clone(),
            writes,
            gateway_va: targets.gateway_va,
            gateways,
            enforcement: Enforcement {
                width_obj: layout.cvars.width_obj,
                height_obj: layout.cvars.height_obj,
                fov_obj: layout.cvars.fov_obj,
                fullscreen_obj: layout.cvars.fullscreen_obj,
                res_x: settings.width,
                res_y: settings.height,
                windowed: settings.windowed,
                base_fov: settings.base_fov,
                default_fov: layout.cvars.default_fov,
            },
        };
        plan.validate(image)?;
        Ok(plan)
    }

    /// Structural checks that must hold for any plan: non-empty writes of equal
    /// expected/replacement length, inside the image, the expected bytes equal
    /// to the snapshot the plan was built from, no two writes overlapping, and
    /// the application order non-decreasing in [`Stage`].
    pub fn validate(&self, image: &Image) -> Result<()> {
        for w in &self.writes {
            if w.replacement.is_empty() || w.expected.len() != w.replacement.len() {
                return Err(Error::plan(format!("malformed write \"{}\"", w.what)));
            }
            if image.slice(w.rva, w.len())? != w.expected.as_slice() {
                return Err(Error::plan(format!(
                    "expected bytes of \"{}\" differ from the image at {:#010x}",
                    w.what,
                    image.va(w.rva)
                )));
            }
        }
        if self.writes.windows(2).any(|p| p[0].stage > p[1].stage) {
            return Err(Error::plan("writes are not ordered by dependency stage"));
        }
        let mut by_address: Vec<&Write> = self.writes.iter().collect();
        by_address.sort_by_key(|w| w.rva);
        if let Some(pair) = by_address.windows(2).find(|p| p[0].end() > p[1].rva) {
            return Err(Error::plan(format!(
                "overlapping writes at {:#010x}",
                image.va(pair[1].rva)
            )));
        }
        if self.gateways.len() != SETTER_COUNT * GATEWAY_SLOT {
            return Err(Error::plan("gateway block has the wrong size"));
        }
        Ok(())
    }

    /// Total bytes the plan rewrites in the game image.
    pub fn bytes_written(&self) -> usize {
        self.writes.iter().map(Write::len).sum()
    }

    /// Multi-line, human-readable listing for logs and test output.
    pub fn summary(&self) -> String {
        let s = &self.settings;
        let mut out = String::new();
        let _ = writeln!(
            out,
            "plan: {}x{} windowed={} keep_ui_aspect={} base_fov={} -> {} writes, {} bytes",
            s.width,
            s.height,
            s.windowed,
            s.keep_ui_aspect,
            s.base_fov,
            self.writes.len(),
            self.bytes_written()
        );
        for w in &self.writes {
            let _ = writeln!(
                out,
                "  {:#010x} {:>2} B  {}  [{} -> {}]",
                self.base.wrapping_add(w.rva),
                w.len(),
                w.what,
                hex(&w.expected),
                hex(&w.replacement)
            );
        }
        let _ = write!(
            out,
            "  gateways: {} bytes at {:#010x}",
            self.gateways.len(),
            self.gateway_va
        );
        out
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Canvas constants, mouse mapping, outer clip, private 1/height and the
/// two-stub root offset (see module docs). All offsets are relative to the
/// original function layout verified by the recogniser.
fn plan_centered_ui(b: &mut Builder<'_>, layout: &Layout, settings: &Settings) -> Result<()> {
    let image = b.image;
    let g = &layout.gui;
    let canvas = UiCanvas::centered(settings.width, settings.height);
    b.put_f32(g.canvas_width, canvas.width, "GUI canvas width")?;
    b.put_f32(g.canvas_height, canvas.height, "GUI canvas height")?;
    b.put_f32(g.mouse_width, canvas.width, "mouse mapping width")?;
    b.put_f32(g.mouse_height, canvas.height, "mouse mapping height")?;
    b.put_f32(g.clip_width, canvas.width, "root clip width")?;
    b.put_f32(g.clip_height, canvas.height, "root clip height")?;
    b.put_f32(g.recip_width, canvas.recip_width, "GUI 1/canvas width")?;

    // 1/height is shared with unrelated game code, so the GUI gets a private
    // copy in the alignment gap after the horizontal inverse converter.
    let private_recip = g.inverse_x + 17;
    b.put_f32(
        private_recip,
        canvas.recip_height,
        "private GUI 1/canvas height",
    )?;
    let private_va = image.va(private_recip).to_le_bytes().to_vec();
    for &operand in &g.vertical_refs {
        b.put_stage(
            Stage::Operand,
            operand,
            private_va.clone(),
            "GUI vertical scale operand",
        )?;
    }

    // Root element offset: the call that positions the root is redirected to a
    // stub that rewrites its two stacked float arguments (x, then y) and
    // continues into the real position function.
    let stub_x = g.forward_x + 17;
    let stub_y = g.forward_y + 17;
    let (stub_x_va, stub_y_va) = (image.va(stub_x), image.va(stub_y));
    b.put(
        stub_x,
        stubs::set_stack_arg_then_jump(4, canvas.offset_x, stub_x_va, stub_y_va),
        "root offset stub (x)",
    )?;
    b.put(
        stub_y,
        stubs::set_stack_arg_then_jump(8, canvas.offset_y, stub_y_va, g.root_call_target_va),
        "root offset stub (y)",
    )?;
    b.put_stage(
        Stage::Redirect,
        g.root_call + 1,
        stubs::rel32_operand(image.va(g.root_call), stub_x_va).to_vec(),
        "root position call -> stub",
    )
}

/// Detours for the five setters and the gateway code that preserves the
/// replaced instruction. Returns the gateway block.
fn plan_hooks(b: &mut Builder<'_>, layout: &Layout, targets: &HookTargets) -> Result<Vec<u8>> {
    let mut block = Vec::with_capacity(SETTER_COUNT * GATEWAY_SLOT);
    for (i, &setter) in layout.cvars.setters.iter().enumerate() {
        let head = b.image.slice(setter, SETTER_HEAD.len())?;
        if head != SETTER_HEAD {
            return Err(Error::inconsistent(
                "setter does not start with the expected instruction",
            ));
        }
        let setter_va = b.image.va(setter);
        let slot_va = targets.gateway_va.wrapping_add((i * GATEWAY_SLOT) as u32);
        block.extend(stubs::gateway(
            head,
            slot_va,
            setter_va + SETTER_HEAD.len() as u32,
            GATEWAY_SLOT,
        ));
        b.put_stage(
            Stage::Detour,
            setter,
            stubs::detour6(setter_va, targets.entries[i]).to_vec(),
            "CVar setter hook",
        )?;
    }
    Ok(block)
}
