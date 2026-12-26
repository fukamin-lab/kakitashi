//! Reference tensor replay, for the local synthetic spike only.
use rten::{Model, RunOptions, ThreadPool};
use rten_tensor::NdTensor;
use std::{
    fs,
    io::{Read, Write},
    sync::Arc,
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let models = [
        Model::load(fs::read("det.onnx")?)?,
        Model::load(fs::read("rec.onnx")?)?,
    ];
    let pool = Arc::new(ThreadPool::with_num_threads(6));
    let mut input = std::io::stdin().lock();
    let mut out = std::io::stdout().lock();
    let mut head = [0; 20];
    while input.read_exact(&mut head).is_ok() {
        let mut dims = head
            .as_chunks::<4>()
            .0
            .iter()
            .map(|s| u32::from_le_bytes(*s) as usize);
        let k = dims.next().unwrap();
        let shape: [usize; 4] = std::array::from_fn(|_| dims.next().unwrap());
        let n: usize = shape.iter().product();
        assert!(n < 30_000_000);
        let mut b = vec![0; n * 4];
        input.read_exact(&mut b)?;
        let data: Vec<f32> = b
            .as_chunks::<4>()
            .0
            .iter()
            .map(|s| f32::from_le_bytes(*s))
            .collect();
        let opts = RunOptions::default().with_thread_pool(Some(pool.clone()));
        let output = models[k]
            .run_one(NdTensor::from_data(shape, data).into(), Some(opts))?
            .into_tensor::<f32>()
            .unwrap()
            .into_data();
        let buf: Vec<u8> = if k == 0 {
            output.iter().flat_map(|v| v.to_le_bytes()).collect()
        } else {
            output
                .as_chunks::<18710>()
                .0
                .iter()
                .flat_map(|row| {
                    let mut i = 0;
                    for j in 1..row.len() {
                        if row[j] > row[i] {
                            i = j
                        }
                    }
                    (i as u32).to_le_bytes()
                })
                .collect()
        };
        out.write_all(&buf)?;
        out.flush()?;
    }
    Ok(())
}
