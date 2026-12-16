//! Pure-Rust bounded Draft 2020-12 JSON Schema subset validator (`O(B)` time, zero `jsonschema` crate).
//!
//! Replaces the `jsonschema` dependency (~90 transitive crates) for validating
//! research graph records (`record.schema.json`) and verification receipts
//! (`verification/receipt.schema.json`). Every unrecognized schema keyword or
//! unsupported format fails closed at compile time so constraints are never
//! silently skipped.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

/// Hard nesting depth limit for both schemas and JSON instances (`O(D)` stack space).
pub const MAX_SCHEMA_DEPTH: usize = 32;

/// JSON primitive type accepted by the `type` keyword.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JsonType {
    Object,
    Array,
    String,
    Integer,
    Number,
    Boolean,
    Null,
}

impl JsonType {
    fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "object" => Ok(Self::Object),
            "array" => Ok(Self::Array),
            "string" => Ok(Self::String),
            "integer" => Ok(Self::Integer),
            "number" => Ok(Self::Number),
            "boolean" => Ok(Self::Boolean),
            "null" => Ok(Self::Null),
            other => Err(format!("unsupported JSON Schema type `{other}`")),
        }
    }

    fn matches(self, value: &Value) -> bool {
        match self {
            Self::Object => value.is_object(),
            Self::Array => value.is_array(),
            Self::String => value.is_string(),
            Self::Integer => {
                value.is_i64()
                    || value.is_u64()
                    || value
                        .as_f64()
                        .is_some_and(|f| f.is_finite() && f.fract() == 0.0)
            }
            Self::Number => value.is_number(),
            Self::Boolean => value.is_boolean(),
            Self::Null => value.is_null(),
        }
    }
}

/// Supported string `format` validators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StringFormat {
    /// RFC 3339 / ISO 8601 full-date (`YYYY-MM-DD`) with Gregorian calendar bounds.
    Date,
}

/// Single deterministic token in an anchored `^...$` ASCII pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PatternAtom {
    /// Literal ASCII byte.
    Literal(u8),
    /// Inclusive ASCII character class bitmap (128 bits).
    Class([bool; 128]),
}

impl PatternAtom {
    fn matches(&self, byte: u8) -> bool {
        match self {
            Self::Literal(lit) => byte == *lit,
            Self::Class(table) => (byte as usize) < 128 && table[byte as usize],
        }
    }
}

/// Bounded repetition quantifier for one [`PatternAtom`].
#[derive(Debug, Clone, PartialEq, Eq)]
struct PatternToken {
    atom: PatternAtom,
    min: usize,
    max: Option<usize>,
}

/// Backtracking-free anchored pattern compiled from a `pattern` keyword (`^...$`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct AnchoredPattern {
    raw: String,
    tokens: Vec<PatternToken>,
}

impl AnchoredPattern {
    fn compile(raw: &str) -> Result<Self, String> {
        let inner = raw
            .strip_prefix('^')
            .and_then(|s| s.strip_suffix('$'))
            .ok_or_else(|| format!("pattern `{raw}` must be anchored with `^` and `$`"))?;
        let bytes = inner.as_bytes();
        let mut i = 0usize;
        let mut tokens = Vec::new();
        while i < bytes.len() {
            let atom = if bytes[i] == b'[' {
                i += 1;
                let mut table = [false; 128];
                let mut closed = false;
                while i < bytes.len() {
                    if bytes[i] == b']' {
                        closed = true;
                        i += 1;
                        break;
                    }
                    let start = bytes[i];
                    if !start.is_ascii() {
                        return Err(format!("non-ASCII character in pattern `{raw}`"));
                    }
                    if i + 2 < bytes.len() && bytes[i + 1] == b'-' && bytes[i + 2] != b']' {
                        let end = bytes[i + 2];
                        if !end.is_ascii() || start > end {
                            return Err(format!("invalid character range in pattern `{raw}`"));
                        }
                        for b in start..=end {
                            table[b as usize] = true;
                        }
                        i += 3;
                    } else {
                        table[start as usize] = true;
                        i += 1;
                    }
                }
                if !closed {
                    return Err(format!("unclosed character class in pattern `{raw}`"));
                }
                PatternAtom::Class(table)
            } else if bytes[i] == b'\\' {
                i += 1;
                if i >= bytes.len() || !bytes[i].is_ascii() {
                    return Err(format!("invalid escape in pattern `{raw}`"));
                }
                let lit = bytes[i];
                i += 1;
                PatternAtom::Literal(lit)
            } else if matches!(bytes[i], b'(' | b')' | b'|' | b'.' | b'^' | b'$') {
                return Err(format!(
                    "unsupported regex operator `{}` in pattern `{raw}`",
                    bytes[i] as char
                ));
            } else {
                let lit = bytes[i];
                if !lit.is_ascii() {
                    return Err(format!("non-ASCII literal in pattern `{raw}`"));
                }
                i += 1;
                PatternAtom::Literal(lit)
            };

            let (min, max) = if i < bytes.len() {
                match bytes[i] {
                    b'+' => {
                        i += 1;
                        (1, None)
                    }
                    b'*' => {
                        i += 1;
                        (0, None)
                    }
                    b'?' => {
                        i += 1;
                        (0, Some(1))
                    }
                    b'{' => {
                        i += 1;
                        let start = i;
                        while i < bytes.len() && bytes[i] != b'}' {
                            i += 1;
                        }
                        if i >= bytes.len() {
                            return Err(format!("unclosed quantifier in pattern `{raw}`"));
                        }
                        let spec = std::str::from_utf8(&bytes[start..i])
                            .map_err(|_| format!("non-UTF8 quantifier in pattern `{raw}`"))?;
                        i += 1;
                        if let Some((lo_s, hi_s)) = spec.split_once(',') {
                            let lo = lo_s.parse::<usize>().map_err(|_| {
                                format!("invalid quantifier lower bound in `{raw}`")
                            })?;
                            let hi = if hi_s.is_empty() {
                                None
                            } else {
                                Some(hi_s.parse::<usize>().map_err(|_| {
                                    format!("invalid quantifier upper bound in `{raw}`")
                                })?)
                            };
                            if let Some(hi_v) = hi
                                && hi_v < lo
                            {
                                return Err(format!("inverted quantifier in `{raw}`"));
                            }
                            (lo, hi)
                        } else {
                            let exact = spec
                                .parse::<usize>()
                                .map_err(|_| format!("invalid quantifier in `{raw}`"))?;
                            (exact, Some(exact))
                        }
                    }
                    _ => (1, Some(1)),
                }
            } else {
                (1, Some(1))
            };
            tokens.push(PatternToken { atom, min, max });
        }
        Ok(Self {
            raw: raw.to_owned(),
            tokens,
        })
    }

    /// Evaluates whether `input` matches the full anchored pattern in $O(|s| \cdot |T|)$ time
    /// without backtracking using a dynamic-programming frontier over token positions.
    fn is_match(&self, input: &str) -> bool {
        let bytes = input.as_bytes();
        let n = bytes.len();
        let mut reachable = vec![false; n + 1];
        reachable[0] = true;

        for token in &self.tokens {
            let mut next = vec![false; n + 1];
            for start in 0..=n {
                if !reachable[start] {
                    continue;
                }
                let mut count = 0usize;
                if token.min == 0 {
                    next[start] = true;
                }
                let limit = token.max.unwrap_or(n.saturating_sub(start));
                while count < limit && start + count < n && token.atom.matches(bytes[start + count])
                {
                    count += 1;
                    if count >= token.min {
                        next[start + count] = true;
                    }
                }
            }
            reachable = next;
        }
        reachable[n]
    }
}

/// Additional-properties policy for a JSON object schema.
#[derive(Debug, Clone)]
enum AdditionalProperties {
    Allow,
    Forbid,
    Schema(Box<CompiledSchema>),
}

/// Compiled bounded JSON Schema node.
#[derive(Debug, Clone)]
pub struct CompiledSchema {
    expected_type: Option<JsonType>,
    const_value: Option<Value>,
    enum_values: Option<Vec<Value>>,
    min_length: Option<usize>,
    max_length: Option<usize>,
    minimum: Option<f64>,
    maximum: Option<f64>,
    pattern: Option<AnchoredPattern>,
    format: Option<StringFormat>,
    required: Vec<String>,
    properties: BTreeMap<String, CompiledSchema>,
    additional_properties: AdditionalProperties,
    items: Option<Box<CompiledSchema>>,
    unique_items: bool,
    one_of: Vec<CompiledSchema>,
    all_of: Vec<CompiledSchema>,
    any_of: Vec<CompiledSchema>,
    not: Option<Box<CompiledSchema>>,
    if_schema: Option<Box<CompiledSchema>>,
    then_schema: Option<Box<CompiledSchema>>,
    else_schema: Option<Box<CompiledSchema>>,
}

impl CompiledSchema {
    /// Compiles and meta-validates a Draft 2020-12 JSON Schema object.
    ///
    /// Complexity: $O(S)$ in the byte size of the schema document, $O(D)$ stack depth ($D \le 32$).
    pub fn compile(schema: &Value) -> Result<Self, String> {
        Self::compile_depth(schema, 0)
    }

    fn compile_depth(schema: &Value, depth: usize) -> Result<Self, String> {
        if depth > MAX_SCHEMA_DEPTH {
            return Err(format!("schema nesting exceeds depth {MAX_SCHEMA_DEPTH}"));
        }
        let obj = schema
            .as_object()
            .ok_or_else(|| "JSON Schema node must be an object".to_owned())?;

        let mut expected_type = None;
        let mut const_value = None;
        let mut enum_values = None;
        let mut min_length = None;
        let mut max_length = None;
        let mut minimum = None;
        let mut maximum = None;
        let mut pattern = None;
        let mut format = None;
        let mut required = Vec::new();
        let mut properties = BTreeMap::new();
        let mut additional_properties = AdditionalProperties::Allow;
        let mut items = None;
        let mut unique_items = false;
        let mut one_of = Vec::new();
        let mut all_of = Vec::new();
        let mut any_of = Vec::new();
        let mut not = None;
        let mut if_schema = None;
        let mut then_schema = None;
        let mut else_schema = None;

        for (key, val) in obj {
            match key.as_str() {
                "$schema" | "$id" | "title" | "description" => {
                    if !val.is_string() {
                        return Err(format!("schema keyword `{key}` must be a string"));
                    }
                }
                "type" => {
                    let s = val
                        .as_str()
                        .ok_or_else(|| "schema keyword `type` must be a string".to_owned())?;
                    expected_type = Some(JsonType::parse(s)?);
                }
                "const" => {
                    const_value = Some(val.clone());
                }
                "enum" => {
                    let arr = val
                        .as_array()
                        .ok_or_else(|| "schema keyword `enum` must be an array".to_owned())?;
                    if arr.is_empty() {
                        return Err("schema keyword `enum` must be non-empty".to_owned());
                    }
                    enum_values = Some(arr.clone());
                }
                "minLength" => {
                    let n = val.as_u64().ok_or_else(|| {
                        "schema keyword `minLength` must be a non-negative integer".to_owned()
                    })?;
                    min_length = Some(n as usize);
                }
                "maxLength" => {
                    let n = val.as_u64().ok_or_else(|| {
                        "schema keyword `maxLength` must be a non-negative integer".to_owned()
                    })?;
                    max_length = Some(n as usize);
                }
                "minimum" => {
                    let n = val.as_f64().filter(|f| f.is_finite()).ok_or_else(|| {
                        "schema keyword `minimum` must be a finite number".to_owned()
                    })?;
                    minimum = Some(n);
                }
                "maximum" => {
                    let n = val.as_f64().filter(|f| f.is_finite()).ok_or_else(|| {
                        "schema keyword `maximum` must be a finite number".to_owned()
                    })?;
                    maximum = Some(n);
                }
                "pattern" => {
                    let s = val
                        .as_str()
                        .ok_or_else(|| "schema keyword `pattern` must be a string".to_owned())?;
                    pattern = Some(AnchoredPattern::compile(s)?);
                }
                "format" => {
                    let s = val
                        .as_str()
                        .ok_or_else(|| "schema keyword `format` must be a string".to_owned())?;
                    format = Some(match s {
                        "date" => StringFormat::Date,
                        other => return Err(format!("unsupported schema format `{other}`")),
                    });
                }
                "required" => {
                    let arr = val
                        .as_array()
                        .ok_or_else(|| "schema keyword `required` must be an array".to_owned())?;
                    for elem in arr {
                        let name = elem.as_str().ok_or_else(|| {
                            "schema keyword `required` elements must be strings".to_owned()
                        })?;
                        required.push(name.to_owned());
                    }
                }
                "properties" => {
                    let map = val.as_object().ok_or_else(|| {
                        "schema keyword `properties` must be an object".to_owned()
                    })?;
                    for (prop_name, prop_schema) in map {
                        properties.insert(
                            prop_name.clone(),
                            Self::compile_depth(prop_schema, depth + 1)?,
                        );
                    }
                }
                "additionalProperties" => {
                    additional_properties = if let Some(b) = val.as_bool() {
                        if b {
                            AdditionalProperties::Allow
                        } else {
                            AdditionalProperties::Forbid
                        }
                    } else {
                        AdditionalProperties::Schema(Box::new(Self::compile_depth(val, depth + 1)?))
                    };
                }
                "items" => {
                    items = Some(Box::new(Self::compile_depth(val, depth + 1)?));
                }
                "uniqueItems" => {
                    unique_items = val.as_bool().ok_or_else(|| {
                        "schema keyword `uniqueItems` must be a boolean".to_owned()
                    })?;
                }
                "oneOf" => {
                    one_of = compile_subschema_array("oneOf", val, depth + 1)?;
                }
                "allOf" => {
                    all_of = compile_subschema_array("allOf", val, depth + 1)?;
                }
                "anyOf" => {
                    any_of = compile_subschema_array("anyOf", val, depth + 1)?;
                }
                "not" => {
                    not = Some(Box::new(Self::compile_depth(val, depth + 1)?));
                }
                "if" => {
                    if_schema = Some(Box::new(Self::compile_depth(val, depth + 1)?));
                }
                "then" => {
                    then_schema = Some(Box::new(Self::compile_depth(val, depth + 1)?));
                }
                "else" => {
                    else_schema = Some(Box::new(Self::compile_depth(val, depth + 1)?));
                }
                unknown => {
                    return Err(format!("unsupported JSON Schema keyword `{unknown}`"));
                }
            }
        }

        Ok(Self {
            expected_type,
            const_value,
            enum_values,
            min_length,
            max_length,
            minimum,
            maximum,
            pattern,
            format,
            required,
            properties,
            additional_properties,
            items,
            unique_items,
            one_of,
            all_of,
            any_of,
            not,
            if_schema,
            then_schema,
            else_schema,
        })
    }

    /// Validates one JSON instance and returns all violation diagnostics.
    ///
    /// Complexity: $O(B)$ in the byte length of `value` for fixed compiled schemas;
    /// $O(D)$ auxiliary stack space ($D \le 32$).
    pub fn validate(&self, value: &Value) -> Vec<String> {
        let mut errors = Vec::new();
        self.validate_into(value, "", 0, &mut errors);
        errors
    }

    fn is_valid(&self, value: &Value, depth: usize) -> bool {
        let mut errors = Vec::new();
        self.validate_into(value, "", depth, &mut errors);
        errors.is_empty()
    }

    fn validate_into(
        &self,
        value: &Value,
        schema_path: &str,
        depth: usize,
        errors: &mut Vec<String>,
    ) {
        if depth > MAX_SCHEMA_DEPTH {
            errors.push(format!(
                "JSON instance nesting exceeds depth {MAX_SCHEMA_DEPTH} (schema path {schema_path})"
            ));
            return;
        }

        if let Some(ty) = self.expected_type
            && !ty.matches(value)
        {
            errors.push(format!(
                "value does not match type {ty:?} (schema path {schema_path}/type)"
            ));
        }

        if let Some(expected) = &self.const_value
            && value != expected
        {
            errors.push(format!(
                "value does not equal const {expected} (schema path {schema_path}/const)"
            ));
        }

        if let Some(allowed) = &self.enum_values
            && !allowed.iter().any(|candidate| candidate == value)
        {
            errors.push(format!(
                "value is not in enum (schema path {schema_path}/enum)"
            ));
        }

        if let Some(s) = value.as_str() {
            let char_len = s.chars().count();
            if let Some(min_len) = self.min_length
                && char_len < min_len
            {
                errors.push(format!(
                    "string shorter than minLength {min_len} (schema path {schema_path}/minLength)"
                ));
            }
            if let Some(max_len) = self.max_length
                && char_len > max_len
            {
                errors.push(format!(
                    "string longer than maxLength {max_len} (schema path {schema_path}/maxLength)"
                ));
            }
            if let Some(pat) = &self.pattern
                && !pat.is_match(s)
            {
                errors.push(format!(
                    "string does not match pattern `{}` (schema path {schema_path}/pattern)",
                    pat.raw
                ));
            }
            if let Some(StringFormat::Date) = self.format
                && !is_valid_iso_date(s)
            {
                errors.push(format!(
                    "string `{s}` is not a valid ISO 8601 date (schema path {schema_path}/format)"
                ));
            }
        }

        if let Some(num) = value.as_f64() {
            if let Some(min_val) = self.minimum
                && num < min_val
            {
                errors.push(format!(
                    "number {num} is less than minimum {min_val} (schema path {schema_path}/minimum)"
                ));
            }
            if let Some(max_val) = self.maximum
                && num > max_val
            {
                errors.push(format!(
                    "number {num} exceeds maximum {max_val} (schema path {schema_path}/maximum)"
                ));
            }
        }

        if let Some(map) = value.as_object() {
            for req in &self.required {
                if !map.contains_key(req) {
                    errors.push(format!(
                        "missing required property `{req}` (schema path {schema_path}/required)"
                    ));
                }
            }
            for (k, v) in map {
                if let Some(prop_schema) = self.properties.get(k) {
                    let next_path = format!("{schema_path}/properties/{k}");
                    prop_schema.validate_into(v, &next_path, depth + 1, errors);
                } else {
                    match &self.additional_properties {
                        AdditionalProperties::Allow => {}
                        AdditionalProperties::Forbid => {
                            errors.push(format!(
                                "additional property `{k}` is not allowed (schema path {schema_path}/additionalProperties)"
                            ));
                        }
                        AdditionalProperties::Schema(extra_schema) => {
                            let next_path = format!("{schema_path}/additionalProperties");
                            extra_schema.validate_into(v, &next_path, depth + 1, errors);
                        }
                    }
                }
            }
        }

        if let Some(arr) = value.as_array() {
            if let Some(item_schema) = &self.items {
                let next_path = format!("{schema_path}/items");
                for elem in arr {
                    item_schema.validate_into(elem, &next_path, depth + 1, errors);
                }
            }
            if self.unique_items {
                let mut seen = BTreeSet::new();
                for elem in arr {
                    let canonical = serde_json::to_string(elem).unwrap_or_default();
                    if !seen.insert(canonical) {
                        errors.push(format!(
                            "array contains duplicate items (schema path {schema_path}/uniqueItems)"
                        ));
                        break;
                    }
                }
            }
        }

        if !self.one_of.is_empty() {
            let matches = self
                .one_of
                .iter()
                .filter(|branch| branch.is_valid(value, depth + 1))
                .count();
            if matches != 1 {
                errors.push(format!(
                    "value matched {matches} branches of oneOf, expected 1 (schema path {schema_path}/oneOf)"
                ));
            }
        }

        for (idx, sub) in self.all_of.iter().enumerate() {
            let next_path = format!("{schema_path}/allOf/{idx}");
            sub.validate_into(value, &next_path, depth + 1, errors);
        }

        if !self.any_of.is_empty()
            && !self
                .any_of
                .iter()
                .any(|branch| branch.is_valid(value, depth + 1))
        {
            errors.push(format!(
                "value matched 0 branches of anyOf (schema path {schema_path}/anyOf)"
            ));
        }

        if let Some(negated) = &self.not
            && negated.is_valid(value, depth + 1)
        {
            errors.push(format!(
                "value must not satisfy `not` subschema (schema path {schema_path}/not)"
            ));
        }

        if let Some(cond) = &self.if_schema {
            if cond.is_valid(value, depth + 1) {
                if let Some(then_s) = &self.then_schema {
                    let next_path = format!("{schema_path}/then");
                    then_s.validate_into(value, &next_path, depth + 1, errors);
                }
            } else if let Some(else_s) = &self.else_schema {
                let next_path = format!("{schema_path}/else");
                else_s.validate_into(value, &next_path, depth + 1, errors);
            }
        }
    }
}

fn compile_subschema_array(
    keyword: &str,
    val: &Value,
    depth: usize,
) -> Result<Vec<CompiledSchema>, String> {
    let arr = val
        .as_array()
        .ok_or_else(|| format!("schema keyword `{keyword}` must be an array"))?;
    if arr.is_empty() {
        return Err(format!("schema keyword `{keyword}` must be non-empty"));
    }
    let mut compiled = Vec::with_capacity(arr.len());
    for elem in arr {
        compiled.push(CompiledSchema::compile_depth(elem, depth)?);
    }
    Ok(compiled)
}

/// Validates RFC 3339 / ISO 8601 calendar dates `YYYY-MM-DD` including Gregorian leap years.
pub fn is_valid_iso_date(raw: &str) -> bool {
    let b = raw.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    if !b[0..4].iter().all(u8::is_ascii_digit)
        || !b[5..7].iter().all(u8::is_ascii_digit)
        || !b[8..10].iter().all(u8::is_ascii_digit)
    {
        return false;
    }
    let year = parse_digits(&b[0..4]);
    let month = parse_digits(&b[5..7]);
    let day = parse_digits(&b[8..10]);
    if !(1..=12).contains(&month) {
        return false;
    }
    let is_leap = (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400);
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap {
                29
            } else {
                28
            }
        }
        _ => return false,
    };
    (1..=max_day).contains(&day)
}

fn parse_digits(slice: &[u8]) -> u32 {
    let mut acc = 0u32;
    for &b in slice {
        acc = acc * 10 + u32::from(b - b'0');
    }
    acc
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{CompiledSchema, is_valid_iso_date};

    #[test]
    fn iso_date_validator_enforces_gregorian_calendar_and_leap_years() {
        assert!(is_valid_iso_date("2026-09-28"));
        assert!(is_valid_iso_date("2024-02-29"));
        assert!(is_valid_iso_date("2000-02-29"));
        assert!(!is_valid_iso_date("2026-02-29"));
        assert!(!is_valid_iso_date("1900-02-29"));
        assert!(!is_valid_iso_date("2026-13-45"));
        assert!(!is_valid_iso_date("2026-00-10"));
        assert!(!is_valid_iso_date("2026-04-31"));
        assert!(!is_valid_iso_date("2026-9-28"));
    }

    #[test]
    fn pattern_compiler_matches_receipt_patterns_and_rejects_bad_inputs() {
        let schema = CompiledSchema::compile(&json!({
            "type": "object",
            "required": ["check_id", "commit", "sha"],
            "properties": {
                "check_id": { "type": "string", "pattern": "^[a-z0-9-]+$" },
                "commit": { "type": "string", "pattern": "^[0-9a-f]{40}$" },
                "sha": { "type": "string", "pattern": "^[0-9a-f]{64}$" }
            }
        }))
        .expect("compile pattern schema");

        let ok = json!({
            "check_id": "check-layers-1",
            "commit": "0".repeat(40),
            "sha": "a".repeat(64)
        });
        assert!(schema.validate(&ok).is_empty());

        let bad_id = json!({
            "check_id": "Check_Bad",
            "commit": "0".repeat(40),
            "sha": "a".repeat(64)
        });
        assert!(!schema.validate(&bad_id).is_empty());

        let bad_len = json!({
            "check_id": "ok-1",
            "commit": "0".repeat(39),
            "sha": "a".repeat(64)
        });
        assert!(!schema.validate(&bad_len).is_empty());
    }

    #[test]
    fn unknown_keywords_fail_closed_at_compile_time() {
        let err = CompiledSchema::compile(&json!({
            "type": "object",
            "$ref": "#/$defs/anything"
        }))
        .expect_err("unknown keyword must fail closed");
        assert!(err.contains("$ref"));
    }

    #[test]
    fn if_then_not_and_one_of_enforce_exact_semantics() {
        let schema = CompiledSchema::compile(&json!({
            "type": "object",
            "properties": {
                "result": { "enum": ["passed", "not-run"] },
                "evidence": { "type": "object" }
            },
            "allOf": [
                {
                    "if": { "properties": { "result": { "const": "not-run" } } },
                    "then": { "not": { "required": ["evidence"] } }
                }
            ]
        }))
        .expect("compile conditional schema");

        assert!(schema.validate(&json!({"result": "not-run"})).is_empty());
        assert!(
            !schema
                .validate(&json!({"result": "not-run", "evidence": {}}))
                .is_empty()
        );
    }
}
