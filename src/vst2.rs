//! Minimal, safe Steinberg VST 2.4 C-ABI layer.
//!
//! Unlike the deprecated `vst` crate (which illegally stores its `PluginCache` in
//! `AEffect.user` — a field hosts such as Equalizer APO overwrite — and writes
//! 32 bytes into 8-byte `kVstMaxParamStrLen` buffers), this module:
//! - Stores all plugin state exclusively in `AEffect.object`.
//! - Never reads or writes `AEffect.user`.
//! - Bounds every string copy strictly to the VST 2.4 spec size.
//! - Uses zero heap allocations on the audio thread.

use crate::dsp::{Params, VoiceProcessor};
use std::ffi::c_void;
use std::ptr;

const VST_MAGIC: i32 = 0x5673_7450; // 'VstP'
const EFF_FLAGS_CAN_REPLACING: i32 = 1 << 4;
const PLUG_CATEG_EFFECT: isize = 1;
const VST_VERSION: isize = 2400;

const NUM_PROGRAMS: i32 = 1;
const NUM_PARAMS: i32 = 6;
const NUM_INPUTS: i32 = 2;
const NUM_OUTPUTS: i32 = 2;

const MAX_PARAM_STR_LEN: usize = 8; // kVstMaxParamStrLen (incl. NUL)
const MAX_PROG_NAME_LEN: usize = 24; // kVstMaxProgNameLen
const MAX_EFFECT_NAME_LEN: usize = 32; // kVstMaxEffectNameLen
const MAX_VENDOR_STR_LEN: usize = 64; // kVstMaxVendorStrLen
const MAX_PRODUCT_STR_LEN: usize = 64; // kVstMaxProductStrLen

// VST 2.4 dispatcher opcodes
const EFF_OPEN: i32 = 0;
const EFF_CLOSE: i32 = 1;
const EFF_GET_PROGRAM_NAME: i32 = 5;
const EFF_GET_PARAM_LABEL: i32 = 6;
const EFF_GET_PARAM_DISPLAY: i32 = 7;
const EFF_GET_PARAM_NAME: i32 = 8;
const EFF_SET_SAMPLE_RATE: i32 = 10;
const EFF_SET_BLOCK_SIZE: i32 = 11;
const EFF_MAINS_CHANGED: i32 = 12;
const EFF_EDIT_GET_RECT: i32 = 13;
const EFF_EDIT_OPEN: i32 = 14;
const EFF_EDIT_CLOSE: i32 = 15;
const EFF_EDIT_IDLE: i32 = 19;
const EFF_GET_PLUG_CATEGORY: i32 = 35;
const EFF_GET_EFFECT_NAME: i32 = 45;
const EFF_GET_VENDOR_STRING: i32 = 47;
const EFF_GET_PRODUCT_STRING: i32 = 48;
const EFF_GET_VENDOR_VERSION: i32 = 49;
const EFF_CAN_DO: i32 = 51;
const EFF_GET_TAIL_SIZE: i32 = 52;
const EFF_GET_VST_VERSION: i32 = 58;

pub type HostCallbackProc = extern "C" fn(
    effect: *mut AEffect,
    opcode: i32,
    index: i32,
    value: isize,
    ptr: *mut c_void,
    opt: f32,
) -> isize;

type DispatcherProc = extern "C" fn(
    effect: *mut AEffect,
    opcode: i32,
    index: i32,
    value: isize,
    ptr: *mut c_void,
    opt: f32,
) -> isize;

type ProcessProc =
    extern "C" fn(effect: *mut AEffect, inputs: *const *const f32, outputs: *const *mut f32, sample_frames: i32);

type SetParameterProc = extern "C" fn(effect: *mut AEffect, index: i32, parameter: f32);
type GetParameterProc = extern "C" fn(effect: *mut AEffect, index: i32) -> f32;

#[repr(C)]
pub struct AEffect {
    pub magic: i32,
    pub dispatcher: DispatcherProc,
    pub process: ProcessProc,
    pub set_parameter: SetParameterProc,
    pub get_parameter: GetParameterProc,
    pub num_programs: i32,
    pub num_params: i32,
    pub num_inputs: i32,
    pub num_outputs: i32,
    pub flags: i32,
    pub resvd1: isize,
    pub resvd2: isize,
    pub initial_delay: i32,
    pub real_qualities: i32,
    pub off_qualities: i32,
    pub io_ratio: f32,
    pub object: *mut c_void,
    pub user: *mut c_void,
    pub unique_id: i32,
    pub version: i32,
    pub process_replacing: ProcessProc,
    pub process_double_replacing: *const c_void,
    pub future: [u8; 56],
}

struct PluginInstance {
    params: Params,
    processor: VoiceProcessor,
}

impl PluginInstance {
    fn new() -> Self {
        Self {
            params: Params::new(),
            processor: VoiceProcessor::new(),
        }
    }
}

/// Copies up to `max_bytes - 1` ASCII/UTF-8 bytes plus a single trailing NUL.
/// Returns `1` on success, `0` if `dst` is null or empty.
unsafe fn copy_cstr(dst: *mut c_void, src: &str, max_bytes: usize) -> isize {
    if dst.is_null() || max_bytes == 0 {
        return 0;
    }
    let bytes = src.as_bytes();
    let n = bytes.len().min(max_bytes - 1);
    let out = dst as *mut u8;
    unsafe {
        ptr::copy_nonoverlapping(bytes.as_ptr(), out, n);
        *out.add(n) = 0;
    }
    1
}

unsafe fn instance<'a>(effect: *mut AEffect) -> Option<&'a mut PluginInstance> {
    if effect.is_null() {
        return None;
    }
    let obj = unsafe { (*effect).object } as *mut PluginInstance;
    if obj.is_null() {
        None
    } else {
        Some(unsafe { &mut *obj })
    }
}

extern "C" fn set_parameter(effect: *mut AEffect, index: i32, value: f32) {
    if let Some(inst) = unsafe { instance(effect) } {
        inst.params.set(index, value);
    }
}

extern "C" fn get_parameter(effect: *mut AEffect, index: i32) -> f32 {
    match unsafe { instance(effect) } {
        Some(inst) => inst.params.get(index),
        None => 0.0,
    }
}

extern "C" fn process_replacing(
    effect: *mut AEffect,
    inputs: *const *const f32,
    outputs: *const *mut f32,
    sample_frames: i32,
) {
    if sample_frames <= 0 || inputs.is_null() || outputs.is_null() {
        return;
    }
    let Some(inst) = (unsafe { instance(effect) }) else {
        return;
    };
    let n = sample_frames as usize;

    let in0_ptr = unsafe { *inputs };
    let in1_ptr = unsafe { *inputs.add(1) };
    let out0_ptr = unsafe { *outputs };
    let out1_ptr = unsafe { *outputs.add(1) };

    if in0_ptr.is_null() || in1_ptr.is_null() || out0_ptr.is_null() || out1_ptr.is_null() {
        return;
    }

    // Phase 1: read inputs completely and drop shared slices before taking `&mut` outputs.
    // This eliminates Rust aliasing UB when hosts call `processReplacing` in place (in == out).
    {
        let in0 = unsafe { std::slice::from_raw_parts(in0_ptr, n) };
        let in1 = unsafe { std::slice::from_raw_parts(in1_ptr, n) };
        inst.processor.enqueue_inputs(in0, Some(in1));
    }

    // Phase 2: process complete blocks and write outputs.
    let out0 = unsafe { std::slice::from_raw_parts_mut(out0_ptr, n) };
    let out1 = unsafe { std::slice::from_raw_parts_mut(out1_ptr, n) };
    inst.processor
        .process_and_write(out0, Some(out1), &inst.params);
}

extern "C" fn dispatcher(
    effect: *mut AEffect,
    opcode: i32,
    index: i32,
    value: isize,
    ptr: *mut c_void,
    _opt: f32,
) -> isize {
    if effect.is_null() {
        return 0;
    }

    match opcode {
        EFF_OPEN => 0,
        EFF_CLOSE => {
            unsafe {
                let obj = (*effect).object as *mut PluginInstance;
                if !obj.is_null() {
                    (*effect).object = ptr::null_mut();
                    drop(Box::from_raw(obj));
                }
                drop(Box::from_raw(effect));
            }
            0
        }
        EFF_GET_PROGRAM_NAME => unsafe { copy_cstr(ptr, "Default", MAX_PROG_NAME_LEN) },
        EFF_GET_PARAM_NAME => {
            let name = match index {
                0 => "Denoise",
                1 => "AGC",
                2 => "Headrm",
                3 => "MaxGain",
                4 => "MaxNois",
                5 => "OutGain",
                _ => "",
            };
            unsafe { copy_cstr(ptr, name, MAX_PARAM_STR_LEN) }
        }
        EFF_GET_PARAM_DISPLAY => {
            let Some(inst) = (unsafe { instance(effect) }) else {
                return 0;
            };
            let text = match index {
                0 => if inst.params.denoise_on() { "On" } else { "Off" }.to_string(),
                1 => if inst.params.agc_on() { "On" } else { "Off" }.to_string(),
                2 => format!("{:.1}", inst.params.headroom_db()),
                3 => format!("{:.1}", inst.params.max_gain_db()),
                4 => format!("{:.1}", inst.params.max_noise_dbfs()),
                5 => format!("{:+.1}", inst.params.output_gain_db()),
                _ => String::new(),
            };
            unsafe { copy_cstr(ptr, &text, MAX_PARAM_STR_LEN) }
        }
        EFF_GET_PARAM_LABEL => {
            let label = match index {
                2 | 3 | 5 => "dB",
                4 => "dBFS",
                _ => "",
            };
            unsafe { copy_cstr(ptr, label, MAX_PARAM_STR_LEN) }
        }
        EFF_SET_SAMPLE_RATE | EFF_SET_BLOCK_SIZE => 0,
        EFF_MAINS_CHANGED => {
            if value == 1 {
                if let Some(inst) = unsafe { instance(effect) } {
                    inst.processor.reset();
                }
            }
            0
        }
        EFF_EDIT_GET_RECT | EFF_EDIT_OPEN | EFF_EDIT_CLOSE | EFF_EDIT_IDLE => 0,
        EFF_GET_PLUG_CATEGORY => PLUG_CATEG_EFFECT,
        EFF_GET_EFFECT_NAME => unsafe { copy_cstr(ptr, "DPDFNet2 + AGC2", MAX_EFFECT_NAME_LEN) },
        EFF_GET_VENDOR_STRING => unsafe { copy_cstr(ptr, "Rare", MAX_VENDOR_STR_LEN) },
        EFF_GET_PRODUCT_STRING => {
            unsafe { copy_cstr(ptr, "DPDFNet2 + WebRTC AGC2", MAX_PRODUCT_STR_LEN) }
        }
        EFF_GET_VENDOR_VERSION => 1000,
        EFF_CAN_DO => 0,
        EFF_GET_TAIL_SIZE => 1,
        EFF_GET_VST_VERSION => VST_VERSION,
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn VSTPluginMain(_host: Option<HostCallbackProc>) -> *mut AEffect {
    let instance = Box::new(PluginInstance::new());
    let effect = Box::new(AEffect {
        magic: VST_MAGIC,
        dispatcher,
        process: process_replacing,
        set_parameter,
        get_parameter,
        num_programs: NUM_PROGRAMS,
        num_params: NUM_PARAMS,
        num_inputs: NUM_INPUTS,
        num_outputs: NUM_OUTPUTS,
        flags: EFF_FLAGS_CAN_REPLACING,
        resvd1: 0,
        resvd2: 0,
        initial_delay: (dc_denoise::DELAY + dc_denoise::BLOCK) as i32,
        real_qualities: 0,
        off_qualities: 0,
        io_ratio: 0.0,
        object: Box::into_raw(instance) as *mut c_void,
        user: ptr::null_mut(),
        unique_id: 0x4450_4446,
        version: 1000,
        process_replacing,
        process_double_replacing: ptr::null(),
        future: [0u8; 56],
    });
    Box::into_raw(effect)
}

#[cfg(target_os = "windows")]
#[unsafe(no_mangle)]
#[allow(non_snake_case)]
pub extern "C" fn MAIN(host: Option<HostCallbackProc>) -> *mut AEffect {
    VSTPluginMain(host)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dc_denoise::BLOCK;

    extern "C" fn dummy_host(
        _effect: *mut AEffect,
        _opcode: i32,
        _index: i32,
        _value: isize,
        _ptr: *mut c_void,
        _opt: f32,
    ) -> isize {
        0
    }

    fn rms(samples: &[f32]) -> f32 {
        let sum: f64 = samples.iter().map(|s| (*s as f64) * (*s as f64)).sum();
        (sum / samples.len().max(1) as f64).sqrt() as f32
    }

    #[test]
    fn vst2_c_abi_survives_overwritten_user_field_and_8byte_param_buffers() {
        let effect = VSTPluginMain(Some(dummy_host));
        assert!(!effect.is_null());

        unsafe {
            assert_eq!((*effect).magic, VST_MAGIC);
            // Simulate Equalizer APO overwriting AEffect.user with host data!
            (*effect).user = 0xDEAD_BEEFusize as *mut c_void;

            assert_eq!(((*effect).dispatcher)(effect, EFF_OPEN, 0, 0, ptr::null_mut(), 0.0), 0);
            assert_eq!(((*effect).dispatcher)(effect, EFF_GET_VST_VERSION, 0, 0, ptr::null_mut(), 0.0), 2400);
            assert_eq!(((*effect).dispatcher)(effect, EFF_EDIT_OPEN, 0, 0, ptr::null_mut(), 0.0), 0);

            // Guarded 8-byte buffers (kVstMaxParamStrLen) to verify zero overflow.
            for idx in 0..NUM_PARAMS {
                for op in [EFF_GET_PARAM_NAME, EFF_GET_PARAM_DISPLAY, EFF_GET_PARAM_LABEL] {
                    let mut buf = [0xAAu8; 16];
                    let ret = ((*effect).dispatcher)(
                        effect,
                        op,
                        idx,
                        0,
                        buf.as_mut_ptr() as *mut c_void,
                        0.0,
                    );
                    assert_eq!(ret, 1);
                    assert!(buf[..8].contains(&0), "missing NUL in 8-byte param buffer");
                    assert!(buf[8..].iter().all(|&b| b == 0xAA), "buffer overflow past 8 bytes!");
                }
            }

            // Disable AGC and verify real DPDFNet2 attenuation via processReplacing.
            ((*effect).set_parameter)(effect, 1, 0.0);
            assert_eq!(((*effect).dispatcher)(effect, EFF_MAINS_CHANGED, 0, 1, ptr::null_mut(), 0.0), 0);

            let mut seed: u32 = 0x9E37_79B9;
            let mut next_noise = || -> f32 {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                ((seed as f32 / u32::MAX as f32) * 2.0 - 1.0) * 0.05
            };

            let mut in_all = Vec::with_capacity(BLOCK * 60);
            let mut out_all = Vec::with_capacity(BLOCK * 60);
            let zeros = [0.0f32; BLOCK];
            for _ in 0..60 {
                let in0: [f32; BLOCK] = std::array::from_fn(|_| next_noise());
                let mut out0 = [0.0f32; BLOCK];
                let mut out1 = [0.0f32; BLOCK];
                let in_ptrs: [*const f32; 2] = [in0.as_ptr(), zeros.as_ptr()];
                let out_ptrs: [*mut f32; 2] = [out0.as_mut_ptr(), out1.as_mut_ptr()];
                ((*effect).process_replacing)(effect, in_ptrs.as_ptr(), out_ptrs.as_ptr(), BLOCK as i32);
                in_all.extend_from_slice(&in0);
                out_all.extend_from_slice(&out0);
            }

            let in_rms = rms(&in_all[BLOCK * 30..]);
            let out_rms = rms(&out_all[BLOCK * 30..]);
            let atten_db = 20.0 * (in_rms / out_rms.max(1e-9)).log10();
            assert!(
                atten_db > 15.0,
                "expected >15 dB noise attenuation via VST2 C-ABI, got {atten_db:.1} dB"
            );

            // Also test true in-place aliasing (inputs == outputs), as Equalizer APO does.
            let mut buf0 = [0.2f32; BLOCK];
            let mut buf1 = [0.0f32; BLOCK];
            let in_ptrs: [*const f32; 2] = [buf0.as_ptr(), buf1.as_ptr()];
            let out_ptrs: [*mut f32; 2] = [buf0.as_mut_ptr(), buf1.as_mut_ptr()];
            ((*effect).process_replacing)(effect, in_ptrs.as_ptr(), out_ptrs.as_ptr(), BLOCK as i32);
            assert!(buf0.iter().all(|s| s.is_finite() && s.abs() <= 0.99));

            assert_eq!(((*effect).dispatcher)(effect, EFF_CLOSE, 0, 0, ptr::null_mut(), 0.0), 0);
        }
    }
}
