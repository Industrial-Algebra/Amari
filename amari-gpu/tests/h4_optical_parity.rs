//! Adapter-required Lee mask readback; no encoder is used as the oracle.
#![cfg(feature = "holographic")]
use amari_gpu::{GpuHolographicError, GpuOpticalField};
use amari_holographic::optical::{LeeEncoderConfig, OpticalError, OpticalRotorField as F};
#[tokio::test]
async fn h4_optical_parity() {
    for rows in [1, 4] {
        let s = (1024, rows);
        let gpu = GpuOpticalField::new(s)
            .await
            .expect("optical device required");
        eprintln!("optical adapter: {:?}", gpu.adapter_info());
        assert_eq!(GpuOpticalField::should_use_gpu(1024 * rows), rows == 4);
        if rows == 4 {
            let cpu = amari_holographic::optical::OpticalFieldAlgebra::new(s).unwrap();
            let n = gpu.field_size();
            let mixed = F::new(
                (0..n).map(|i| 0.136 + (i % 19) as f32 * 0.12).collect(),
                (0..n).map(|i| (i % 23) as f32 / 11.).collect(),
                s,
            )
            .unwrap();
            let uniform = F::uniform(0.136, 1., s).unwrap();
            // These distinct representations cannot take the structural-identity shortcut.
            let cross = gpu.similarity(&uniform, &mixed).await.unwrap();
            let expected = cpu.similarity(&uniform, &mixed).unwrap();
            assert!((cross - expected).abs() <= 5e-7);
            eprintln!("distinct-field WGSL cosine={cross} CPU={expected}, pixels={n}");
            for f in [&uniform, &mixed, &F::uniform(-1.173, 1e-6, s).unwrap()] {
                assert_eq!(gpu.similarity(f, &f.clone()).await.unwrap(), 1.0);
            }
            let dark = F::uniform(0.136, 0., s).unwrap();
            assert!(matches!(
                gpu.similarity(&dark, &dark).await,
                Err(GpuHolographicError::Optical(OpticalError::ZeroNorm))
            ));
        }
        let cfg = LeeEncoderConfig::new(s, 8. / 1024.).unwrap();
        for p in [0.37_f32, -0.37] {
            for (a, n) in [(0_f32, 0), (0.25, 80), (0.5, 176), (0.75, 272), (1., 512)] {
                let f = F::uniform(p, a, s).unwrap();
                let h = gpu.encode_lee_amplitude(&f, &cfg).await.unwrap();
                let mut row = [0_u8; 128];
                for x in 0..1024 {
                    let t = std::f64::consts::TAU * 8. * x as f64 / 1024.;
                    if a != 0. && (t + f64::from(p)).cos() > f64::from(a).asin().cos() {
                        row[x / 8] |= 1 << (x % 8);
                    }
                }
                assert_eq!(h.popcount(), rows * n);
                assert_eq!(h.as_bytes(), row.repeat(rows));
            }
        }
        let f = F::uniform(0.2, 0.5, s).unwrap();
        let g = F::uniform(0.4, 0.8, s).unwrap();
        let b = gpu.bind(&f, &g).await.unwrap();
        for i in 0..b.len() {
            assert!((b.amplitudes()[i] - 0.4).abs() < 5e-7);
            assert!((b.bivectors()[i].atan2(b.scalars()[i]) - 0.6).abs() <= 5e-7);
        }
        for a in [1e-6, 1e10] {
            let f = F::uniform(0., a, s).unwrap();
            let g = F::uniform(0.7, a, s).unwrap();
            assert_eq!(gpu.similarity(&f, &f).await.unwrap(), 1.);
            assert!((gpu.similarity(&f, &g).await.unwrap() - 0.7_f32.cos()).abs() <= 5e-7);
        }
        let bad = F::uniform(0., 2., s).unwrap();
        assert!(matches!(
            gpu.encode_lee_amplitude(&bad, &cfg).await,
            Err(GpuHolographicError::Optical(
                OpticalError::AmplitudeOutOfRange
            ))
        ));
        let wrong = LeeEncoderConfig::new((rows, 1024), 0.1).unwrap();
        assert!(matches!(
            gpu.encode_lee_amplitude(&f, &wrong).await,
            Err(GpuHolographicError::Optical(OpticalError::ShapeMismatch))
        ));
        eprintln!("optical path: shader={} pixels={} masks=10 bytes_per_mask={} (each byte and row checked)",rows==4,rows*1024,rows*128);
    }
}
