// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Whisper's text decoder with a memory: each step looks at the new word only.
//!
//! Why: candle's own decoder reads the whole sentence again for each word, so a caption of 30 words cost 15 times the
//! work. Here each layer keeps the keys and values of the words so far, and those of the sound (made one time for each
//! phrase). The numbers are the same (test `the_memory_changes_nothing` in whisper.rs). Used by: whisper.rs.

use candle_core::{Device, Result, Tensor, D};
use candle_nn::{embedding, layer_norm, linear, linear_no_bias, ops::softmax_last_dim, Embedding, LayerNorm, Linear, Module, VarBuilder};
use candle_transformers::models::whisper::Config;

/// One attention: to the words so far, or to the sound.
struct Attention {
    q: Linear,
    k: Linear,
    v: Linear,
    out: Linear,
    heads: usize,
    /// The keys (already turned and scaled) and values that it keeps.
    kept: Option<(Tensor, Tensor)>,
}

impl Attention {
    fn load(n: usize, heads: usize, vb: VarBuilder) -> Result<Attention> {
        Ok(Attention { q: linear(n, n, vb.pp("q_proj"))?, k: linear_no_bias(n, n, vb.pp("k_proj"))?, v: linear(n, n, vb.pp("v_proj"))?, out: linear(n, n, vb.pp("out_proj"))?, heads, kept: None })
    }
    /// Splits a tensor into its heads: (1, heads, words, width).
    fn split(&self, x: &Tensor) -> Result<Tensor> {
        let (b, t, n) = x.dims3()?;
        x.reshape((b, t, self.heads, n / self.heads))?.transpose(1, 2)?.contiguous()
    }
    /// Gives the keys and values of `x`.
    fn pair(&self, x: &Tensor) -> Result<(Tensor, Tensor)> {
        Ok((self.split(&self.k.forward(x)?)?.transpose(2, 3)?.contiguous()?, self.split(&self.v.forward(x)?)?))
    }
    /// Looks from `x` at what is kept. `mask` hides the words that come later.
    fn look(&self, x: &Tensor, mask: Option<&Tensor>) -> Result<Tensor> {
        let (k, v) = self.kept.as_ref().ok_or_else(|| candle_core::Error::Msg("nothing kept".into()))?;
        let q = self.split(&self.q.forward(x)?)?;
        let mut w = (q.matmul(k)? / ((x.dim(D::Minus1)? / self.heads) as f64).sqrt())?;
        if let Some(m) = mask {
            w = w.broadcast_add(m)?;
        }
        self.out.forward(&softmax_last_dim(&w)?.matmul(v)?.transpose(1, 2)?.flatten_from(2)?)
    }
}

/// One layer: the words, the sound, then the two linears.
struct Layer {
    words: Attention,
    words_ln: LayerNorm,
    sound: Attention,
    sound_ln: LayerNorm,
    up: Linear,
    down: Linear,
    ln: LayerNorm,
}

/// The decoder of one model.
pub struct Decoder {
    words: Embedding,
    places: Tensor,
    layers: Vec<Layer>,
    ln: LayerNorm,
    /// The word table, turned: it changes the last layer into the chance of each word.
    table: Tensor,
    /// The count of words that the layers have kept.
    at: usize,
}

impl Decoder {
    /// Loads the decoder from the model's `model.decoder`.
    pub fn load(vb: VarBuilder, cfg: &Config) -> Result<Decoder> {
        let (n, heads) = (cfg.d_model, cfg.decoder_attention_heads);
        let words = embedding(cfg.vocab_size, n, vb.pp("embed_tokens"))?;
        let layers = (0..cfg.decoder_layers).map(|i| {
            let v = vb.pp(format!("layers.{i}"));
            Ok(Layer {
                words: Attention::load(n, heads, v.pp("self_attn"))?,
                words_ln: layer_norm(n, 1e-5, v.pp("self_attn_layer_norm"))?,
                sound: Attention::load(n, heads, v.pp("encoder_attn"))?,
                sound_ln: layer_norm(n, 1e-5, v.pp("encoder_attn_layer_norm"))?,
                up: linear(n, 4 * n, v.pp("fc1"))?,
                down: linear(4 * n, n, v.pp("fc2"))?,
                ln: layer_norm(n, 1e-5, v.pp("final_layer_norm"))?,
            })
        }).collect::<Result<Vec<_>>>()?;
        let table = words.embeddings().t()?.contiguous()?;
        Ok(Decoder { places: vb.get((cfg.max_target_positions, n), "embed_positions.weight")?, ln: layer_norm(n, 1e-5, vb.pp("layer_norm"))?, words, layers, table, at: 0 })
    }

    /// Begins a phrase: forgets the words and takes the sound (the encoder's output).
    pub fn begin(&mut self, sound: &Tensor) -> Result<()> {
        self.at = 0;
        for l in &mut self.layers {
            l.words.kept = None;
            l.sound.kept = Some(l.sound.pair(sound)?);
        }
        Ok(())
    }

    /// Takes the next words. Gives, for each one, the score of each word that can come after it: (words, vocabulary).
    pub fn step(&mut self, new: &[u32]) -> Result<Tensor> {
        let n = new.len();
        let x = Tensor::new(new, &Device::Cpu)?.unsqueeze(0)?;
        let mut x = self.words.forward(&x)?.broadcast_add(&self.places.narrow(0, self.at, n)?)?;
        // More than one word (the start only): each one sees itself and those before it.
        let mask = if n > 1 {
            let all = self.at + n;
            let m: Vec<f32> = (0..n).flat_map(|i| (0..all).map(move |j| if j > all - n + i { f32::NEG_INFINITY } else { 0.0 })).collect();
            Some(Tensor::from_vec(m, (n, all), &Device::Cpu)?)
        } else {
            None
        };
        for l in &mut self.layers {
            let h = l.words_ln.forward(&x)?;
            let (k, v) = l.words.pair(&h)?;
            l.words.kept = Some(match l.words.kept.take() {
                Some((k0, v0)) => (Tensor::cat(&[&k0, &k], 3)?, Tensor::cat(&[&v0, &v], 2)?),
                None => (k, v),
            });
            x = (&x + l.words.look(&h, mask.as_ref())?)?;
            x = (&x + l.sound.look(&l.sound_ln.forward(&x)?, None)?)?;
            x = (&x + l.down.forward(&l.up.forward(&l.ln.forward(&x)?)?.gelu()?)?)?;
        }
        self.at += n;
        self.ln.forward(&x)?.squeeze(0)?.matmul(&self.table)
    }
}
