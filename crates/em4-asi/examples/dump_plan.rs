//! Dumps the recognised layout and the patch plan of an *unpacked* Em4.exe image as JSON,
//! for external validation tools (e.g. a CPU-emulation harness).
//!
//! ```text
//! cargo run -p em4-asi --example dump_plan -- <image.exe> <ResX> <ResY> <KeepUIAspectRatio 0|1> [BaseFOV] [windowed 0|1]
//! ```
//!
//! Output (stdout): `{ base, settings, layout:{..}, writes:[{va, rva, what, expected_hex,
//! replacement_hex}], forced_focal:[{assigned, forced}], gateway_va, gateway_hex }`. Addresses are absolute virtual addresses.
//! The hook wrapper addresses are placeholders (the runtime allocates the real ones); they only
//! influence the five `CVar setter hook` writes. Nothing is written anywhere.

use em4_asi::image::Image;
use em4_asi::plan::{HookTargets, Plan, Settings};
use em4_asi::recognize::recognize;
use std::fmt::Write as _;

fn hex(b: &[u8]) -> String {
    b.iter().fold(String::new(), |mut s, x| {
        let _ = write!(s, "{x:02x}");
        s
    })
}

fn arg(args: &[String], i: usize, name: &str) -> u32 {
    args.get(i)
        .unwrap_or_else(|| panic!("missing argument {name}"))
        .parse()
        .unwrap_or_else(|_| panic!("argument {name} is not an integer"))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 4 {
        eprintln!(
            "usage: dump_plan <image.exe> <ResX> <ResY> <KeepUIAspectRatio 0|1> [BaseFOV] [windowed 0|1]"
        );
        std::process::exit(2);
    }
    let file = std::fs::read(&args[0]).expect("read image");
    let image = Image::from_file(&file, None).expect("valid PE");
    let layout = recognize(&image).expect("recognition");
    let settings = Settings {
        width: arg(&args, 1, "ResX"),
        height: arg(&args, 2, "ResY"),
        keep_ui_aspect: arg(&args, 3, "KeepUIAspectRatio") != 0,
        base_fov: args.get(4).map_or(0, |_| arg(&args, 4, "BaseFOV")),
        windowed: args.get(5).is_some_and(|_| arg(&args, 5, "windowed") != 0),
    };
    let targets = HookTargets {
        entries: [
            0x1000_0000,
            0x1000_0100,
            0x1000_0200,
            0x1000_0300,
            0x1000_0400,
        ],
        gateway_va: 0x7000_0000,
    };
    let plan = Plan::build(&image, &layout, &settings, &targets).expect("plan");

    let g = &layout.gui;
    let va = |rva: u32| image.va(rva);
    let mut o = String::new();
    let _ = write!(o, "{{\"base\":{},", image.base());
    let _ = write!(
        o,
        "\"settings\":{{\"width\":{},\"height\":{},\"keep_ui_aspect\":{},\"base_fov\":{},\"windowed\":{}}},",
        settings.width,
        settings.height,
        settings.keep_ui_aspect,
        settings.base_fov,
        settings.windowed
    );
    let _ = write!(
        o,
        "\"layout\":{{\"camera_aspect\":{},\"fov_value_va\":{},\"clip_height\":{},\"clip_width\":{},\
         \"root_call\":{},\"root_call_target_va\":{},\"position_fn_va\":{},\"forward_x\":{},\"forward_y\":{},\
         \"inverse_x\":{},\"inverse_y\":{},\"canvas_width\":{},\"canvas_height\":{},\"recip_width\":{},\
         \"recip_height_shared\":{},\"mouse_width\":{},\"mouse_height\":{},\"vertical_refs\":[{}],\
         \"width_obj\":{},\"height_obj\":{},\"fov_obj\":{},\"fullscreen_obj\":{},\"default_fov\":{}}},",
        va(layout.camera_aspect),
        layout.fov_value_va,
        va(g.clip_height),
        va(g.clip_width),
        va(g.root_call),
        g.root_call_target_va,
        g.position_fn_va,
        va(g.forward_x),
        va(g.forward_y),
        va(g.inverse_x),
        va(g.inverse_y),
        va(g.canvas_width),
        va(g.canvas_height),
        va(g.recip_width),
        va(g.recip_height_shared),
        va(g.mouse_width),
        va(g.mouse_height),
        g.vertical_refs
            .iter()
            .map(|&r| va(r).to_string())
            .collect::<Vec<_>>()
            .join(","),
        layout.cvars.width_obj,
        layout.cvars.height_obj,
        layout.cvars.fov_obj,
        layout.cvars.fullscreen_obj,
        layout.cvars.default_fov
    );
    o.push_str("\"writes\":[");
    for (i, w) in plan.writes.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            "{{\"va\":{},\"rva\":{},\"what\":\"{}\",\"expected_hex\":\"{}\",\"replacement_hex\":\"{}\"}}",
            va(w.rva),
            w.rva,
            w.what,
            hex(&w.expected),
            hex(&w.replacement)
        );
    }
    // The focal value the r_fov hook forces after the engine assigned `assigned` (public pure API).
    o.push_str("],\"forced_focal\":[");
    for (i, assigned) in [160.0f32, 250.0, 350.0, 500.0].into_iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            "{{\"assigned\":{assigned},\"forced\":{}}}",
            plan.enforcement.corrected_focal(assigned)
        );
    }
    let _ = write!(
        o,
        "],\"gateway_va\":{},\"gateway_hex\":\"{}\"}}",
        plan.gateway_va,
        hex(&plan.gateways)
    );
    println!("{o}");
}
