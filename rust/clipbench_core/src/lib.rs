//! clipbench_core: the clip scoring of scripts/suggest.py in Rust, called from Python.
//!
//! ```text
//! video = clipbench_core.Video(cues, duration, scenes, peaks, per_sec, motion)
//! video.profile()          # clip_profile.profile(...)
//! video.suggest(profile)   # suggest.suggest(..., model=None, profile=profile)
//! video.items(profile)     # every scored candidate, for the model to rank
//! ```
//!
//! A Video can be kept and scored again for free: the expensive part of building one is copying the lists in.

pub mod score;
pub mod text;
pub mod track;

use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyFloat, PyList, PyString, PyTuple};

use score::{Cue, Item, Profile};

fn number(x: &Bound<'_, PyAny>) -> PyResult<f64> {
    match x.downcast::<PyFloat>() {
        Ok(f) => Ok(f.value()),
        Err(_) => x.extract(),
    }
}

fn line(x: &Bound<'_, PyAny>) -> PyResult<String> {
    match x.downcast::<PyString>() {
        Ok(s) => Ok(s.to_cow()?.into_owned()),
        Err(_) => x.extract(),
    }
}

fn read_cue(cue: &Bound<'_, PyAny>) -> PyResult<Cue> {
    // Cues arrive as [start, end, text] lists or (start, end, text) tuples; anything indexable works.
    if let Ok(l) = cue.downcast::<PyList>() {
        if l.len() >= 3 {
            return Ok(Cue::new(
                number(&l.get_item(0)?)?,
                number(&l.get_item(1)?)?,
                line(&l.get_item(2)?)?,
            ));
        }
    }
    if let Ok(t) = cue.downcast::<PyTuple>() {
        if t.len() >= 3 {
            return Ok(Cue::new(
                number(&t.get_item(0)?)?,
                number(&t.get_item(1)?)?,
                line(&t.get_item(2)?)?,
            ));
        }
    }
    Ok(Cue::new(
        cue.get_item(0)?.extract()?,
        cue.get_item(1)?.extract()?,
        cue.get_item(2)?.extract()?,
    ))
}

fn read_cues(cues: &Bound<'_, PyAny>) -> PyResult<Vec<Cue>> {
    if let Ok(l) = cues.downcast::<PyList>() {
        return l.iter().map(|c| read_cue(&c)).collect();
    }
    cues.iter()?.map(|c| read_cue(&c?)).collect()
}

/// A track of whole numbers: a list of ints, or bytes / bytearray (values 0 to 255).
fn read_track(x: &Bound<'_, PyAny>) -> PyResult<Vec<i64>> {
    if let Ok(b) = x.downcast::<pyo3::types::PyBytes>() {
        return Ok(b.as_bytes().iter().map(|&v| v as i64).collect());
    }
    if let Ok(l) = x.downcast::<PyList>() {
        let mut out = Vec::with_capacity(l.len());
        for v in l.iter() {
            out.push(v.extract::<i64>()?);
        }
        return Ok(out);
    }
    x.extract()
}

fn read_motion(motion: Option<&Bound<'_, PyAny>>) -> PyResult<Option<(Vec<i64>, f64)>> {
    let Some(m) = motion else { return Ok(None) };
    if m.is_none() || !m.is_truthy()? {
        return Ok(None);
    }
    let values = m.call_method1("get", ("values",))?;
    if values.is_none() || !values.is_truthy()? {
        return Ok(None);
    }
    Ok(Some((
        read_track(&values)?,
        m.get_item("per_sec")?.extract()?,
    )))
}

/// (kind, steady) from a profile dict, as suggest.suggest and clip_profile.weights read it.
fn read_profile(profile: &Bound<'_, PyAny>) -> PyResult<(String, bool)> {
    let kind = profile.call_method1("get", ("kind",))?;
    let kind = if kind.is_none() {
        "mixed".to_string()
    } else {
        kind.extract().unwrap_or_else(|_| "mixed".into())
    };
    let steady = profile.call_method1("get", ("steady",))?.is_truthy()?;
    Ok((kind, steady))
}

fn item_dict<'py>(
    py: Python<'py>,
    video: &score::Video,
    it: &Item,
    full: bool,
) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new_bound(py);
    d.set_item("in", it.inn)?;
    d.set_item("out", it.out)?;
    if let Some(p) = it.pieces {
        d.set_item(
            "pieces",
            PyList::new_bound(py, p.iter().map(|x| x.to_vec())),
        )?;
        d.set_item("length", it.length)?;
    }
    d.set_item("text", video.text_of(it))?;
    if full && it.pieces.is_none() {
        d.set_item(
            "before",
            text::last_chars(&video.join(&it.before.lines()), 320),
        )?;
        d.set_item(
            "after",
            text::first_chars(&video.join(&it.after.lines()), 320),
        )?;
        if let Some(s) = it.silent {
            d.set_item("silent", s)?;
        }
    }
    d.set_item("why", &it.why)?;
    let parts = PyDict::new_bound(py);
    for (k, v) in &it.parts {
        parts.set_item(*k, *v)?;
    }
    d.set_item("parts", parts)?;
    d.set_item("score", it.score)?;
    Ok(d)
}

#[pyclass(module = "clipbench_core")]
struct Video {
    inner: score::Video,
}

#[pymethods]
impl Video {
    #[new]
    #[pyo3(signature = (cues, duration, scenes, peaks, per_sec, motion=None, compensated=None))]
    fn new(
        py: Python<'_>,
        cues: &Bound<'_, PyAny>,
        duration: f64,
        scenes: Vec<f64>,
        peaks: &Bound<'_, PyAny>,
        per_sec: f64,
        motion: Option<&Bound<'_, PyAny>>,
        compensated: Option<bool>,
    ) -> PyResult<Self> {
        let peaks = read_track(peaks)
            .map_err(|_| PyTypeError::new_err("peaks must be a list of whole numbers"))?;
        let motion = read_motion(motion)
            .map_err(|_| PyTypeError::new_err("motion values must be whole numbers"))?;
        // Python 3.12 made sum() of floats compensated; match whichever Python is calling.
        let compensated = compensated.unwrap_or_else(|| py.version_info() >= (3, 12));
        let cues = read_cues(cues)?;
        Ok(Video {
            inner: py.allow_threads(|| {
                score::Video::new(cues, duration, scenes, peaks, per_sec, motion, compensated)
            }),
        })
    }

    /// clip_profile.profile for this video.
    fn profile<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let p: Profile = py.allow_threads(|| self.inner.profile());
        let d = PyDict::new_bound(py);
        d.set_item("kind", p.kind)?;
        if self.inner.duration <= 0.0 {
            d.set_item("speech", 0)?;
            d.set_item("cuts", 0)?;
        } else {
            d.set_item("speech", p.speech)?;
            d.set_item("cuts", p.cuts)?;
        }
        d.set_item("pace", p.pace)?;
        d.set_item("steady", p.steady)?;
        Ok(d)
    }

    /// The best clips, as suggest.suggest returns them without a model.
    #[pyo3(signature = (profile=None))]
    fn suggest<'py>(
        &self,
        py: Python<'py>,
        profile: Option<&Bound<'py, PyAny>>,
    ) -> PyResult<Bound<'py, PyList>> {
        let (kind, steady) = self.kind_of(py, profile)?;
        let found = py.allow_threads(|| self.inner.suggest(&kind, steady));
        let list = PyList::empty_bound(py);
        for it in &found {
            list.append(item_dict(py, &self.inner, it, false)?)?;
        }
        Ok(list)
    }

    /// Every scored candidate (length penalty applied), with before/after context for the model.
    #[pyo3(signature = (profile=None))]
    fn items<'py>(
        &self,
        py: Python<'py>,
        profile: Option<&Bound<'py, PyAny>>,
    ) -> PyResult<Bound<'py, PyList>> {
        let (kind, steady) = self.kind_of(py, profile)?;
        let found = py.allow_threads(|| self.inner.items(&kind, steady));
        let list = PyList::empty_bound(py);
        for it in &found {
            list.append(item_dict(py, &self.inner, it, true)?)?;
        }
        Ok(list)
    }
}

impl Video {
    fn kind_of(
        &self,
        py: Python<'_>,
        profile: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<(String, bool)> {
        // suggest.suggest uses `profile or clip_profile.profile(...)`, so an empty profile is measured too.
        match profile {
            Some(p) if p.is_truthy()? => read_profile(p),
            _ => {
                let p = py.allow_threads(|| self.inner.profile());
                Ok((p.kind.to_string(), p.steady))
            }
        }
    }
}

#[pymodule]
fn clipbench_core(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Video>()?;
    m.add("VERSION", env!("CARGO_PKG_VERSION"))?;
    // The suggest.VERSION this scoring copies. When suggest.py moves on without it, Python stops using it.
    m.add("SUGGEST_VERSION", 15)?;
    Ok(())
}
