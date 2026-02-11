pub fn validate_common_string(s: &str) -> bool {
    s.len() <= 255
}

pub fn validate_host(s: &str) -> bool {
    s.len() <= 255 && s.is_ascii()
}

pub fn validate_long_string(s: &str) -> bool {
    s.len() <= 4096
}
