pub mod dsp;

use dsp::{Params, VoiceProcessor};
use std::sync::Arc;
use vst::{
    buffer::AudioBuffer,
    plugin::{Category, HostCallback, Info, Plugin, PluginParameters},
    plugin_main,
};

struct DpdfAgcPlugin {
    params: Arc<Params>,
    processor: VoiceProcessor,
}

impl Default for DpdfAgcPlugin {
    fn default() -> Self {
        Self {
            params: Arc::new(Params::new()),
            processor: VoiceProcessor::new(),
        }
    }
}

impl Plugin for DpdfAgcPlugin {
    fn new(_host: HostCallback) -> Self {
        Self::default()
    }

    fn get_info(&self) -> Info {
        Info {
            name: "DPDFNet2 + WebRTC AGC2".to_string(),
            vendor: "Rare".to_string(),
            unique_id: 0x44504446,
            inputs: 2,
            outputs: 2,
            parameters: 6,
            category: Category::Effect,
            initial_delay: (dc_denoise::DELAY + dc_denoise::BLOCK) as i32,
            ..Default::default()
        }
    }

    fn get_parameter_object(&mut self) -> Arc<dyn PluginParameters> {
        Arc::clone(&self.params) as Arc<dyn PluginParameters>
    }

    fn resume(&mut self) {
        self.processor.reset();
    }

    fn process(&mut self, buffer: &mut AudioBuffer<f32>) {
        let (inputs, mut outputs) = buffer.split();
        let in_slices: Vec<&[f32]> = inputs.into_iter().collect();
        let mut out_slices: Vec<&mut [f32]> = outputs.into_iter().collect();
        self.processor
            .process_block(&in_slices, &mut out_slices, &self.params);
    }
}

impl PluginParameters for Params {
    fn get_parameter(&self, index: i32) -> f32 {
        self.get(index)
    }

    fn set_parameter(&self, index: i32, value: f32) {
        self.set(index, value);
    }

    fn get_parameter_name(&self, index: i32) -> String {
        match index {
            0 => "Denoise",
            1 => "AGC",
            2 => "Headroom",
            3 => "Max Gain",
            4 => "Max Noise",
            5 => "Output Gain",
            _ => "",
        }
        .to_string()
    }

    fn get_parameter_text(&self, index: i32) -> String {
        match index {
            0 => if self.denoise_on() { "On" } else { "Off" }.to_string(),
            1 => if self.agc_on() { "On" } else { "Off" }.to_string(),
            2 => format!("{:.1}", self.headroom_db()),
            3 => format!("{:.1}", self.max_gain_db()),
            4 => format!("{:.1}", self.max_noise_dbfs()),
            5 => format!("{:+.1}", self.output_gain_db()),
            _ => String::new(),
        }
    }

    fn get_parameter_label(&self, index: i32) -> String {
        match index {
            2 | 3 | 5 => "dB",
            4 => "dBFS",
            _ => "",
        }
        .to_string()
    }
}

plugin_main!(DpdfAgcPlugin);
