const minPermanentPasswordLength = 7;

// Count Unicode scalar values, just like the Rust password setter.
bool isValidNewPermanentPassword(String value) =>
    value.trim().runes.length >= minPermanentPasswordLength;
