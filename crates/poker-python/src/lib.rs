use pyo3::prelude::*;

#[pyfunction]
fn protocol_version() -> u32 {
    poker_core::protocol_version()
}

#[pymodule]
fn poker_engine(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(protocol_version, m)?)?;
    Ok(())
}
