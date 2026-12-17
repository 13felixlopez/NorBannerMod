//! What stands out in a picture (a person, an animal, a building), cut out
//! of it, so something can be drawn behind it: the depth clock.
//!
//! A small neural network (U²-Net's light version, `assets/models`) runs in
//! Windows' own machine learning engine, on this computer. It takes about a
//! second, once for each wallpaper.

use windows::{
    AI::MachineLearning::{LearningModel, LearningModelBinding, LearningModelSession, TensorFloat},
    Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference},
    core::{HSTRING, Interface, Result},
};

use crate::icons::IconImage;

static MODEL: &[u8] = include_bytes!("../../../assets/models/u2netp.onnx");

/// The network sees pictures of this side.
const SIDE: usize = 320;

/// `image` with everything but its subject see-through (premultiplied).
/// `None` when nothing stands out, or nearly everything does: there would
/// be no depth to show. Requires COM on the thread.
#[must_use]
pub fn cut_out(image: &IconImage) -> Option<IconImage> {
    let (w, h) = (image.width as usize, image.height as usize);
    if w < 2 || h < 2 || image.bgra.len() < w * h * 4 {
        return None;
    }
    let mask = match look(&shrink(image)) {
        Ok(mask) => mask,
        Err(error) => {
            crate::log::line(&format!("could not find the wallpaper's subject: {error}"));
            return None;
        }
    };
    let mask = stretch(&mask)?;
    let mut bgra = image.bgra[..w * h * 4].to_vec();
    for (y, row) in bgra.chunks_exact_mut(w * 4).enumerate() {
        for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let a = at(&mask, x, y, w, h);
            for c in px {
                *c = (f32::from(*c) * a).round() as u8;
            }
        }
    }
    Some(IconImage {
        width: image.width,
        height: image.height,
        bgra,
    })
}

/// The picture at the network's size, as it was taught to see them: each
/// colour on its own plane, red first, centred on the usual photograph's.
fn shrink(image: &IconImage) -> Vec<f32> {
    let (w, h) = (image.width as usize, image.height as usize);
    let mut out = vec![0.0; SIDE * SIDE * 3];
    let mut brightest = 1.0_f32;
    for y in 0..SIDE {
        let rows = y * h / SIDE..((y + 1) * h / SIDE).max(y * h / SIDE + 1);
        for x in 0..SIDE {
            let columns = x * w / SIDE..((x + 1) * w / SIDE).max(x * w / SIDE + 1);
            let count = (rows.len() * columns.len()) as f32;
            let mut sum = [0.0_f32; 3];
            for row in rows.clone() {
                for column in columns.clone() {
                    let px = &image.bgra[(row * w + column) * 4..][..3];
                    for (s, c) in sum.iter_mut().zip(px.iter().rev()) {
                        *s += f32::from(*c);
                    }
                }
            }
            for (plane, s) in sum.iter().enumerate() {
                let v = s / count;
                brightest = brightest.max(v);
                out[plane * SIDE * SIDE + y * SIDE + x] = v;
            }
        }
    }
    for (plane, (mean, spread)) in [(0.485, 0.229), (0.456, 0.224), (0.406, 0.225)]
        .into_iter()
        .enumerate()
    {
        for v in &mut out[plane * SIDE * SIDE..][..SIDE * SIDE] {
            *v = (*v / brightest - mean) / spread;
        }
    }
    out
}

/// How much each point belongs to the subject.
fn look(input: &[f32]) -> Result<Vec<f32>> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(MODEL)?;
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    let model =
        LearningModel::LoadFromStream(&RandomAccessStreamReference::CreateFromStream(&stream)?)?;
    let session = LearningModelSession::CreateFromModel(&model)?;
    let binding = LearningModelBinding::CreateFromSession(&session)?;
    let shape = windows_collections::IIterable::<i64>::from(vec![1, 3, SIDE as i64, SIDE as i64]);
    let tensor = TensorFloat::CreateFromArray(&shape, input)?;
    binding.Bind(&model.InputFeatures()?.GetAt(0)?.Name()?, &tensor)?;
    let results = session.Evaluate(&binding, &HSTRING::new())?;
    // The first output is the finished mask; the others are its drafts.
    let name = model.OutputFeatures()?.GetAt(0)?.Name()?;
    let mask: TensorFloat = results.Outputs()?.Lookup(&name)?.cast()?;
    let view = mask.GetAsVectorView()?;
    let mut out = vec![0.0; view.Size()? as usize];
    view.GetMany(0, &mut out)?;
    session.Close()?;
    model.Close()?;
    Ok(out)
}

/// The mask from 0 to 1 with firmer edges, if there is a subject in it.
fn stretch(mask: &[f32]) -> Option<Vec<f32>> {
    if mask.len() < SIDE * SIDE {
        return None;
    }
    let mask = &mask[..SIDE * SIDE];
    let low = mask.iter().copied().fold(f32::INFINITY, f32::min);
    let high = mask.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    // Nowhere is it sure of a subject.
    if !(high > 0.5 && high - low > 0.25) {
        return None;
    }
    let out: Vec<f32> = mask
        .iter()
        .map(|v| {
            let t = (((v - low) / (high - low) - 0.1) / 0.8).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        })
        .collect();
    let share = out.iter().sum::<f32>() / out.len() as f32;
    (0.005..0.85).contains(&share).then_some(out)
}

/// The mask at pixel `(x, y)` of a `w`×`h` picture, smoothly between its
/// points.
fn at(mask: &[f32], x: usize, y: usize, w: usize, h: usize) -> f32 {
    let place = |v: usize, size: usize| {
        let p = ((v as f32 + 0.5) * SIDE as f32 / size as f32 - 0.5).clamp(0.0, SIDE as f32 - 1.0);
        let first = p as usize;
        (first, (first + 1).min(SIDE - 1), p - first as f32)
    };
    let (x0, x1, fx) = place(x, w);
    let (y0, y1, fy) = place(y, h);
    let row = |y: usize| mask[y * SIDE + x0] * (1.0 - fx) + mask[y * SIDE + x1] * fx;
    row(y0) * (1.0 - fy) + row(y1) * fy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mask_without_a_subject_is_none() {
        assert!(stretch(&vec![0.01; SIDE * SIDE]).is_none());
        // Everything is the subject: nothing could go behind it.
        let mut full = vec![1.0; SIDE * SIDE];
        full[0] = 0.0;
        assert!(stretch(&full).is_none());
    }

    #[test]
    fn a_mask_is_stretched_over_the_picture() {
        let mut mask = vec![0.0; SIDE * SIDE];
        for row in mask.as_chunks_mut::<SIDE>().0 {
            row[SIDE / 2..].fill(1.0);
        }
        let mask = stretch(&mask).unwrap_or_default();
        assert_eq!(mask.len(), SIDE * SIDE, "half of it is the subject");
        assert!(at(&mask, 10, 50, 1000, 100) < 0.01);
        assert!(at(&mask, 990, 50, 1000, 100) > 0.99);
    }

    /// Windows' engine understands the network: a bright disc on black is
    /// found where it is.
    #[test]
    #[ignore = "runs the network (about a second)"]
    fn finds_a_disc() {
        // SAFETY: COM for this test thread.
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            )
        };
        let (w, h) = (640_u32, 360_u32);
        let mut bgra = Vec::new();
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let inside = (x - 320).pow(2) + (y - 180).pow(2) < 90 * 90;
                bgra.extend(if inside {
                    [60, 120, 250, 255]
                } else {
                    [20, 14, 12, 255]
                });
            }
        }
        let cut = cut_out(&IconImage {
            width: w,
            height: h,
            bgra,
        });
        assert!(cut.is_some(), "a subject");
        let Some(cut) = cut else { return };
        let alpha = |x: usize, y: usize| cut.bgra[(y * w as usize + x) * 4 + 3];
        assert!(alpha(320, 180) > 200, "{}", alpha(320, 180));
        assert!(alpha(20, 20) < 40, "{}", alpha(20, 20));
    }
}
