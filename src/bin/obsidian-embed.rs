use ort::{session::Session, value::Tensor};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, BufRead, Write},
    path::PathBuf,
};
use tokenizers::Tokenizer;

const DIM: usize = 384;
const CHUNK: usize = 254;

fn main() -> tokenizers::Result<()> {
    let root = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("missing model directory")?,
    );
    // Persisted vectors require the same weights and vocabulary.
    let checked = |name: &str, digest: &str| -> tokenizers::Result<Vec<u8>> {
        let bytes = fs::read(root.join(name))?;
        if Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
            != digest
        {
            return Err("model checksum mismatch".into());
        }
        Ok(bytes)
    };
    let mut tokenizer = Tokenizer::from_bytes(checked(
        "tokenizer.json",
        "be50c3628f2bf5bb5e3a7f17b1f74611b2561a3a27eeab05e5aa30f411572037",
    )?)?;
    tokenizer.with_padding(None).with_truncation(None)?;
    let mut session = Session::builder(&ort::init().build()?)?
        .with_intra_threads(1)
        .map_err(ort::Error::<()>::from)?
        .with_inter_threads(1)
        .map_err(ort::Error::<()>::from)?
        .commit_from_memory(&checked(
            "model.onnx",
            "6fd5d72fe4589f189f8ebc006442dbb529bb7ce38f8082112682524616046452",
        )?)?;

    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let text: String = serde_json::from_str(&line?)?;
        let encoding = tokenizer.encode(text, false)?;
        let ids = encoding.get_ids();
        let count = ids.len().div_ceil(CHUNK).clamp(1, 8);
        let mut vector = [0f32; DIM];
        for i in 0..count {
            let chunk = &ids[i * CHUNK..ids.len().min((i + 1) * CHUNK)];
            let len = chunk.len() + 2;
            let mut tokens = Vec::with_capacity(len);
            tokens.push(101i64);
            tokens.extend(chunk.iter().copied().map(i64::from));
            tokens.push(102);
            let shape = [1, len];
            let outputs = session.run(ort::inputs! {
                "input_ids" => Tensor::from_array((shape, tokens))?,
                "attention_mask" => Tensor::from_array((shape, vec![1i64; len]))?,
                "token_type_ids" => Tensor::from_array((shape, vec![0i64; len]))?,
            })?;
            let (shape, hidden) = outputs[0].try_extract_tensor::<f32>()?;
            if **shape != [1, len as i64, DIM as i64] {
                return Err("invalid model output shape".into());
            }
            let mut sum = [0f32; DIM];
            for row in hidden.as_chunks::<DIM>().0 {
                for (value, x) in sum.iter_mut().zip(row) {
                    *value += x;
                }
            }
            for (value, x) in vector.iter_mut().zip(sum) {
                *value += x / len as f32;
            }
        }
        let mean = vector.map(|x| x / count as f32);
        let norm = mean.iter().map(|x| x * x).sum::<f32>().sqrt();
        if !norm.is_finite() || norm == 0.0 {
            return Err("invalid embedding".into());
        }
        out.write_all(mean.map(|x| (x / norm).to_le_bytes()).as_flattened())?;
        out.flush()?;
    }
    Ok(())
}
