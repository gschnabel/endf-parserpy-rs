use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};
use endf::value::{EndfKey, EndfValue};

/// Convert an EndfValue to a Python object.
pub fn endf_value_to_py(py: Python<'_>, val: &EndfValue) -> PyResult<Py<PyAny>> {
    match val {
        EndfValue::Int(v) => Ok(v.into_pyobject(py)?.into_any().unbind()),
        EndfValue::Float(v) | EndfValue::PreservedFloat(v, _) => Ok(v.into_pyobject(py)?.into_any().unbind()),
        EndfValue::Str(s) => Ok(s.into_pyobject(py)?.into_any().unbind()),
        EndfValue::Dict(d) => {
            let dict = PyDict::new(py);
            for (k, v) in d {
                let py_key = endf_key_to_py(py, k)?;
                let py_val = endf_value_to_py(py, v)?;
                dict.set_item(py_key, py_val)?;
            }
            Ok(dict.into_any().unbind())
        }
        EndfValue::List(l) => {
            let list = PyList::empty(py);
            for item in l {
                match item {
                    Some(v) => list.append(endf_value_to_py(py, v)?)?,
                    None => list.append(py.None())?,
                }
            }
            Ok(list.into_any().unbind())
        }
    }
}

fn endf_key_to_py(py: Python<'_>, key: &EndfKey) -> PyResult<Py<PyAny>> {
    match key {
        EndfKey::Int(v) => Ok(v.into_pyobject(py)?.into_any().unbind()),
        EndfKey::Str(s) => Ok(s.into_pyobject(py)?.into_any().unbind()),
    }
}

/// Convert a Python object to an EndfValue.
pub fn py_to_endf_value(obj: &Bound<'_, PyAny>) -> PyResult<EndfValue> {
    if let Ok(v) = obj.extract::<i64>() {
        Ok(EndfValue::Int(v))
    } else if let Ok(v) = obj.extract::<f64>() {
        Ok(EndfValue::Float(v))
    } else if let Ok(v) = obj.extract::<String>() {
        Ok(EndfValue::Str(v))
    } else if let Ok(dict) = obj.cast::<PyDict>() {
        // Always convert Python dicts to EndfValue::Dict.
        // The interpreter stores all data (including table body sections
        // with NBT/INT/x/y) as Dict, never as Table. The Table type is
        // only used internally by record readers and should not appear
        // in the data dictionary.
        let mut map = endf::value::FxIndexMap::default();
        for (k, v) in dict.iter() {
            let key = py_to_endf_key(&k)?;
            let val = py_to_endf_value(&v)?;
            map.insert(key, val);
        }
        Ok(EndfValue::Dict(map))
    } else if let Ok(list) = obj.cast::<PyList>() {
        let mut items = Vec::new();
        for item in list.iter() {
            if item.is_none() {
                items.push(None);
            } else {
                items.push(Some(py_to_endf_value(&item)?));
            }
        }
        Ok(EndfValue::List(items))
    } else if obj.is_none() {
        Ok(EndfValue::Int(0))
    } else {
        Err(PyErr::new::<pyo3::exceptions::PyTypeError, _>(
            format!("unsupported type: {}", obj.get_type().name()?),
        ))
    }
}

fn py_to_endf_key(obj: &Bound<'_, PyAny>) -> PyResult<EndfKey> {
    if let Ok(v) = obj.extract::<i64>() {
        Ok(EndfKey::Int(v))
    } else if let Ok(v) = obj.extract::<String>() {
        Ok(EndfKey::Str(v))
    } else {
        Err(PyErr::new::<pyo3::exceptions::PyTypeError, _>(
            format!("dict key must be int or str, got {}", obj.get_type().name()?),
        ))
    }
}
