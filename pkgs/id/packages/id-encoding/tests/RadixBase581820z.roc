import encoding.Base58
import encoding.Radix

RadixBase581820z := {}.{}

# Radix padding_len across unpadded (block=0), Base64 (block=4), and Base32 (block=8).
expect Radix.padding_len(0, 0) == 0
    and Radix.padding_len(5, 0) == 0
    and Radix.padding_len(0, 4) == 0
    and Radix.padding_len(1, 4) == 3
    and Radix.padding_len(2, 4) == 2
    and Radix.padding_len(3, 4) == 1
    and Radix.padding_len(4, 4) == 0
    and Radix.padding_len(2, 8) == 6
    and Radix.padding_len(7, 8) == 1

# Radix encoded_len for empty, Base16 (4-bit), Base32 (5-bit), and Base64 (6-bit).
expect Radix.encoded_len(0, 6, 4) == 0
    and Radix.encoded_len(5, 0, 4) == 0
    and Radix.encoded_len(1, 4, 0) == 2
    and Radix.encoded_len(3, 4, 0) == 6
    and Radix.encoded_len(1, 6, 4) == 4
    and Radix.encoded_len(3, 6, 4) == 4
    and Radix.encoded_len(4, 6, 4) == 8
    and Radix.encoded_len(1, 5, 8) == 8
    and Radix.encoded_len(5, 5, 8) == 8

# Radix backwards involution and index_of lookup.
expect Radix.backwards([1.U8, 2, 3, 4]) == [4.U8, 3, 2, 1]
    and Radix.backwards(Radix.backwards([9.U8, 8, 7])) == [9.U8, 8, 7]
    and Radix.index_of([10.U8, 20, 30], 20) == 1
    and Radix.index_of([10.U8, 20, 30], 99) == 3

# Base58 round-trips for empty, leading-zero bytes, and arbitrary UTF-8 strings.
expect Base58.encode([]) == ""
    and Base58.decode("") == Ok([])
    and Base58.encode([0]) == "1"
    and Base58.encode([0, 0, 0]) == "111"
    and Base58.leading_zeros("111abc") == 3
    and Base58.decode("111") == Ok([0, 0, 0])

expect {
    sample = [0.U8, 0, 1, 42, 127, 255]
    encoded = Base58.encode(sample)
    Base58.is_valid(encoded)
        and Base58.leading_zeros(encoded) == 2
        and Base58.decode(encoded) == Ok(sample)
}

expect {
    text = "developing-today/id"
    encoded = Base58.encode_str(text)
    Base58.is_valid(encoded) and Base58.decode_str_lossy(encoded) == Ok(text)
}

# Base58 alphabet excludes lookalike characters 0, O, I, l and reports exact invalid offsets.
expect List.len(Str.to_utf8(Base58.alphabet_str)) == 58
    and Base58.is_valid(Base58.alphabet_str)
    and !Base58.is_valid_char(48) # '0'
    and !Base58.is_valid_char(79) # 'O'
    and !Base58.is_valid_char(73) # 'I'
    and !Base58.is_valid_char(108) # 'l'
    and Base58.is_valid_char(49) # '1'
    and Base58.decode("1230abc") == Err(InvalidChar(3))
    and Base58.decode("O") == Err(InvalidChar(0))
