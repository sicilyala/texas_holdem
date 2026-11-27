use pyo3::prelude::*;

#[pyfunction]
fn protocol_version() -> u32 {
    poker_core::protocol_version()
}

/// Read and validate the same runtime configuration used by the server.
#[pyfunction]
fn load_config(py: Python<'_>, path: &str) -> PyResult<Py<PyAny>> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| pyo3::exceptions::PyOSError::new_err(error.to_string()))?;
    let config = poker_core::GameConfig::from_json(&text)
        .map_err(pyo3::exceptions::PyValueError::new_err)?;
    let result = pyo3::types::PyDict::new(py);
    result.set_item("ruleset_id", config.ruleset_id)?;
    result.set_item("min_player_count", config.min_player_count)?;
    result.set_item("max_player_count", config.max_player_count)?;
    result.set_item("default_player_count", config.default_player_count)?;
    result.set_item("chip_unit", config.chip_unit)?;
    result.set_item("small_blind", config.small_blind)?;
    result.set_item("big_blind", config.big_blind)?;
    result.set_item("initial_stack", config.initial_stack)?;
    result.set_item("action_timeout_seconds", config.action_timeout_seconds)?;
    Ok(result.into_any().unbind())
}

#[pymodule]
fn poker_engine(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(protocol_version, m)?)?;
    m.add_function(wrap_pyfunction!(load_config, m)?)?;
    Ok(())
}
