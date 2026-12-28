//! Fields whose value a person picks rather than types: a date, a time, a colour, a slider. Text put into one the way
//! it is put into other fields changes nothing, and pressed as keys it lands in the parts of the date in the order the
//! browser's language shows them, so the value is set as the field's picker would set it.

use serde_json::Value;

/// Sets the field `e` to the text `t` when it is one of these, in a script that has both; other fields fall through.
/// The value is set by the browser's own setter, not one the page's framework put on the element, so the framework
/// sees the change. A value the field does not take, or its form would then refuse, leaves it as it was.
pub(crate) const SET: &str = "if (e.tagName === 'INPUT' && ['date', 'time', 'datetime-local', 'month', 'week', 'color', 'range'].includes(e.type)) {
            if (e.disabled || e.readOnly) return 'picked:{}';
            const set = v => Object.getOwnPropertyDescriptor(e.ownerDocument.defaultView.HTMLInputElement.prototype, 'value').set.call(e, v);
            const before = e.value; const want = e.type === 'datetime-local' ? t.trim().replace(' ', 'T') : t.trim();
            set(want);
            const outside = e.validity.rangeUnderflow || e.validity.rangeOverflow || e.validity.stepMismatch;
            const took = e.type === 'range' ? want !== '' && Number(e.value) === Number(want) : e.type === 'color' ? e.value.toLowerCase() === want.toLowerCase() : e.value !== '' || want === '';
            if (!took || outside) { set(before); return 'picked:' + JSON.stringify({ type: e.type, min: e.min, max: e.max, step: e.step }); }
            e.dispatchEvent(new Event('input', { bubbles: true, composed: true })); e.dispatchEvent(new Event('change', { bubbles: true }));
            return 'done';
        }";

/// Why field `n` did not take `text`, from what [`SET`] told of the field: how its value is written and the limits it
/// has.
pub(crate) fn refused(n: u64, text: &str, field: &str) -> String {
    let field: Value = serde_json::from_str(field).unwrap_or_default();
    let of = |key: &str| field.get(key).and_then(Value::as_str).filter(|v| !v.is_empty());
    let Some(kind) = of("type") else {
        return format!("Element {n} is turned off or read-only, so nothing was written in it.");
    };
    let (what, written) = match kind {
        "date" => ("a date", "2027-01-31"),
        "time" => ("a time", "14:30"),
        "datetime-local" => ("a date and time", "2027-01-31T14:30"),
        "month" => ("a month", "2027-01"),
        "week" => ("a week", "2027-W05"),
        "color" => ("a colour", "#1a2b3c"),
        _ => ("a slider", "a number"),
    };
    let slider = kind == "range";
    let mut limits = vec![];
    if let Some(min) = of("min").or(slider.then_some("0")) {
        limits.push(format!("from {min}"));
    }
    if let Some(max) = of("max").or(slider.then_some("100")) {
        limits.push(format!("to {max}"));
    }
    let unit = match kind {
        "date" => " days",
        "month" => " months",
        "week" => " weeks",
        "time" | "datetime-local" => " seconds",
        _ => "",
    };
    if let Some(step) = of("step").or(slider.then_some("1")) {
        limits.push(format!("in steps of {step}{unit}"));
    }
    let limits = if limits.is_empty() { String::new() } else { format!(", {}", limits.join(" ")) };
    format!("Element {n} is {what} field and did not take {text:?}, so it holds what it held. Write it as {written}{limits}.")
}

#[cfg(test)]
mod tests {
    use super::refused;

    #[test]
    fn a_refused_value_is_told_with_how_the_field_is_written_and_its_limits() {
        let date = refused(4, "31.01.2027", r#"{"type":"date","min":"2027-01-01","max":"","step":""}"#);
        assert!(date.contains("a date field") && date.contains("2027-01-31, from 2027-01-01."), "{date}");
        let slider = refused(5, "150", r#"{"type":"range","min":"","max":"","step":""}"#);
        assert!(slider.contains("from 0 to 100 in steps of 1"), "{slider}");
        let time = refused(7, "14:10", r#"{"type":"time","min":"","max":"","step":"1800"}"#);
        assert!(time.contains("Write it as 14:30, in steps of 1800 seconds."), "{time}");
        assert!(refused(6, "x", "{}").contains("read-only"));
    }
}
