/// Convert a human name into a URL-safe slug.
///
/// ASCII-only and intentionally small; callers should validate uniqueness at
/// the database layer.
pub fn slugify(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut previous_dash = false;

    for character in input.chars() {
        if character.is_ascii_alphanumeric() {
            output.push(character.to_ascii_lowercase());
            previous_dash = false;
        } else if !previous_dash {
            output.push('-');
            previous_dash = true;
        }
    }

    output.trim_matches('-').to_string()
}

#[cfg(test)]
mod tests {
    use super::slugify;

    #[test]
    fn slugifies_human_names() {
        assert_eq!(slugify("My Application"), "my-application");
        assert_eq!(slugify("  API / v2  "), "api-v2");
        assert_eq!(slugify("Already-slugged"), "already-slugged");
    }
}
