//! The five CVar-setter wrappers.
//!
//! Every typed setter is `bool __thiscall Set(CVar* this, <4-byte arg>)`
//! (`ecx = this`, one stack argument, `ret 4`). A thiscall with exactly one
//! stack argument is binary-identical to `fastcall(this, <unused edx>, arg)`,
//! so the wrappers and the calls through the gateways are written as
//! `extern "fastcall"`, which is stable Rust on x86.
//!
//! After the original setter succeeds, the wrapper forces the numeric views
//! of the four overridden CVars (see [`crate::enforce`]). A setter that calls
//! another typed setter would otherwise be enforced twice (and the focal
//! correction applied twice), so only the *outermost* call enforces.

use crate::enforce::{CVAR_BOOL, CVAR_FLOAT, CVAR_INT, CVAR_VTABLE, Enforcement, Numeric};
use crate::plan::GATEWAY_SLOT;
use crate::recognize::SETTER_COUNT;
use std::cell::Cell;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

type Setter = unsafe extern "fastcall" fn(*mut u8, u32, u32) -> u8;

static POLICY: AtomicPtr<Enforcement> = AtomicPtr::new(std::ptr::null_mut());
static GATEWAYS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static DEPTH: Cell<u32> = const { Cell::new(0) };
}

/// Marks one level of setter nesting on this thread for as long as it lives.
/// `outermost` is true only for the first level. Dropping it (also on an
/// unwinding exit) always gives the level back.
struct Nesting {
    outermost: bool,
}

impl Nesting {
    fn enter() -> Self {
        let outermost = DEPTH
            .try_with(|d| {
                let level = d.get().saturating_add(1);
                d.set(level);
                level == 1
            })
            .unwrap_or(false);
        Self { outermost }
    }
}

impl Drop for Nesting {
    fn drop(&mut self) {
        let _ = DEPTH.try_with(|d| d.set(d.get().saturating_sub(1)));
    }
}

/// Addresses of the wrappers, in setter order, for the plan's detours.
pub fn entry_points() -> [u32; SETTER_COUNT] {
    [
        wrapper::<0> as *const () as usize as u32,
        wrapper::<1> as *const () as usize as u32,
        wrapper::<2> as *const () as usize as u32,
        wrapper::<3> as *const () as usize as u32,
        wrapper::<4> as *const () as usize as u32,
    ]
}

/// Publishes the policy and gateway block. Must happen before the detours
/// are written; the policy lives for the rest of the process.
pub fn install(policy: Enforcement, gateway_block: usize) {
    let leaked = Box::into_raw(Box::new(policy));
    POLICY.store(leaked, Ordering::Release);
    GATEWAYS.store(gateway_block, Ordering::Release);
}

/// Whether the gateways were published (detours may reference them, so the
/// block must then never be freed, even if application failed and rolled back).
pub fn is_installed() -> bool {
    GATEWAYS.load(Ordering::Acquire) != 0
}

fn policy() -> Option<&'static Enforcement> {
    // SAFETY: the pointer is either null or a leaked, never-freed Box<Enforcement>.
    unsafe { POLICY.load(Ordering::Acquire).as_ref() }
}

unsafe extern "fastcall" fn wrapper<const N: usize>(this: *mut u8, _edx: u32, arg: u32) -> u8 {
    let block = GATEWAYS.load(Ordering::Acquire);
    if block == 0 {
        return 0; // unreachable once installed; refusing is safer than jumping to null
    }
    // SAFETY: slot N of the gateway block holds the relocated head of setter N
    // followed by a jump into it, so it behaves exactly like the original.
    let original: Setter =
        unsafe { std::mem::transmute(block.wrapping_add(N.wrapping_mul(GATEWAY_SLOT))) };
    let level = Nesting::enter();
    {
        // SAFETY: forwards the caller's own arguments unchanged.
        let result = unsafe { original(this, 0, arg) };
        if result != 0 && level.outermost {
            if let Some(policy) = policy() {
                // SAFETY: `this` is the CVar the engine just assigned.
                unsafe { enforce(this, policy) };
            }
        }
        result
    }
}

/// Forces the numeric views of `object` if it is one of the overridden CVars.
///
/// # Safety
/// `object` must point to a constructed CVar, or to the static storage of one
/// of the four overridden CVars (any address is accepted if it is not one of
/// them: nothing is dereferenced then).
pub unsafe fn enforce(object: *mut u8, policy: &Enforcement) {
    if !policy.targets(object as u32) {
        return;
    }
    // SAFETY: per the contract the object has at least 0x20 readable/writable bytes.
    unsafe {
        let stored = std::ptr::read_unaligned(object.add(CVAR_FLOAT) as *const f32);
        if let Some(value) = policy.forced_value(object as u32, stored) {
            let n = Numeric::from_float(value);
            std::ptr::write_unaligned(object.add(CVAR_FLOAT) as *mut f32, n.float);
            std::ptr::write_unaligned(object.add(CVAR_INT) as *mut i32, n.int);
            *object.add(CVAR_BOOL) = u8::from(n.boolean);
        }
    }
}

/// Applies the policy to objects that were already constructed when the
/// patch landed (late start); unconstructed statics are left to the hooks.
pub fn enforce_constructed(policy: &Enforcement) {
    for address in policy.objects() {
        // SAFETY: the recogniser verified these addresses lie in the module's writable data.
        unsafe {
            let object = address as *mut u8;
            if std::ptr::read_unaligned(object.add(CVAR_VTABLE) as *const u32) != 0 {
                enforce(object, policy);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy_for(object: u32) -> Enforcement {
        Enforcement {
            // All four CVars alias one buffer so every address the policy
            // lists is valid memory (width wins in `forced_value`).
            width_obj: object,
            height_obj: object,
            fov_obj: object,
            fullscreen_obj: object,
            res_x: 2560,
            res_y: 1080,
            windowed: false,
            base_fov: 0,
            default_fov: 160,
        }
    }

    #[test]
    fn enforce_rewrites_all_numeric_views_of_a_target_only() {
        let mut object = [0u8; 0x40];
        let ptr = object.as_mut_ptr();
        let policy = policy_for(ptr as u32);
        // SAFETY: `object` is 0x40 bytes of valid memory, enough for the CVar numeric fields.
        unsafe { enforce(ptr, &policy) };
        let float = f32::from_le_bytes(object[CVAR_FLOAT..CVAR_FLOAT + 4].try_into().unwrap());
        let int = i32::from_le_bytes(object[CVAR_INT..CVAR_INT + 4].try_into().unwrap());
        assert_eq!((float, int, object[CVAR_BOOL]), (2560.0, 2560, 1));

        let mut other = [0u8; 0x40];
        // SAFETY: as above; a non-target object is not touched at all.
        unsafe { enforce(other.as_mut_ptr(), &policy) };
        assert!(other.iter().all(|&b| b == 0));
    }

    #[test]
    fn constructed_objects_only_are_enforced_at_start() {
        let mut object = [0u8; 0x40];
        let policy = policy_for(object.as_mut_ptr() as u32);
        enforce_constructed(&policy);
        assert!(
            object.iter().all(|&b| b == 0),
            "no vtable yet: left to the hooks"
        );
        object[CVAR_VTABLE] = 1;
        enforce_constructed(&policy);
        assert_eq!(object[CVAR_BOOL], 1);
    }
}
