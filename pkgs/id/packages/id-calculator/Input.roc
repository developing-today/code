import Arithmetic

## Pure submission contract from the level-0 calculator design (#19609).
Input := {}.{
    Failure := { code : Str, field : [Absent, Present(Str)] }.{}

    evaluate : Str, Str, Str -> Try(Str, Failure)
    evaluate = |operation, left, right| {
        match parse_operation(operation) {
            Err(failure) => Err(failure)
            Ok(op) =>
                match parse_operand(left, "left") {
                    Err(failure) => Err(failure)
                    Ok(lhs) =>
                        match parse_operand(right, "right") {
                            Err(failure) => Err(failure)
                            Ok(rhs) =>
                                match Arithmetic.eval(op, lhs, rhs) {
                                    Ok(value) => Ok(I64.to_str(value))
                                    Err(Arithmetic.ArithmeticError.DivisionByZero) =>
                                        Err({ code: "division_by_zero", field: Absent })
                                    Err(Arithmetic.ArithmeticError.OutOfRange) =>
                                        Err({ code: "result_out_of_range", field: Absent })
                                }
                        }
                }
        }
    }
}

parse_operation : Str -> Try(Arithmetic.Operation, Input.Failure)
parse_operation = |operation| match operation {
    "add" => Ok(Arithmetic.Operation.Add)
    "subtract" => Ok(Arithmetic.Operation.Subtract)
    "multiply" => Ok(Arithmetic.Operation.Multiply)
    "divide" => Ok(Arithmetic.Operation.Divide)
    _ => Err({ code: "invalid_operation", field: Absent })
}

parse_operand : Str, Str -> Try(I64, Input.Failure)
parse_operand = |raw, field| {
    length = Str.count_utf8_bytes(raw)
    if length > 32 {
        Err({ code: "operand_too_long", field: Present(field) })
    } else {
        bytes = Str.to_utf8(raw)
        start = trim_left(bytes, 0, length)
        end = trim_right(bytes, start, length)
        negative = start < end and byte_at(bytes, start) == 45
        digits_start = if negative { start + 1 } else { start }
        if digits_start == end {
            Err({ code: "invalid_operand", field: Present(field) })
        } else {
            match scan_digits(bytes, digits_start, end, 0, Bool.False) {
                Err(code) => Err({ code, field: Present(field) })
                Ok(value) => Ok(if negative { 0 - value } else { value })
            }
        }
    }
}

byte_at : List(U8), U64 -> U8
byte_at = |bytes, index| List.get(bytes, index) ?? 0

trim_byte : U8 -> Bool
trim_byte = |byte| byte == 32 or byte == 9 or byte == 10 or byte == 13

trim_left : List(U8), U64, U64 -> U64
trim_left = |bytes, index, end| {
    if index < end and trim_byte(byte_at(bytes, index)) {
        trim_left(bytes, index + 1, end)
    } else {
        index
    }
}

trim_right : List(U8), U64, U64 -> U64
trim_right = |bytes, start, end| {
    if end > start and trim_byte(byte_at(bytes, end - 1)) {
        trim_right(bytes, start, end - 1)
    } else {
        end
    }
}

scan_digits : List(U8), U64, U64, I64, Bool -> Try(I64, Str)
scan_digits = |bytes, index, end, magnitude, beyond| {
    if index == end {
        if beyond { Err("operand_out_of_range") } else { Ok(magnitude) }
    } else {
        byte = byte_at(bytes, index)
        if byte < 48 or byte > 57 {
            Err("invalid_operand")
        } else if beyond {
            # Keep checking syntax without accumulating a too-large number.
            scan_digits(bytes, index + 1, end, magnitude, Bool.True)
        } else {
            next = magnitude * 10 + (byte - 48).to_u64().to_i64_wrap()
            if next > 1000000000 {
                scan_digits(bytes, index + 1, end, magnitude, Bool.True)
            } else {
                scan_digits(bytes, index + 1, end, next, Bool.False)
            }
        }
    }
}

success_is : Try(Str, Input.Failure), Str -> Bool
success_is = |result, expected| match result {
    Ok(value) => value == expected
    Err(_) => Bool.False
}

failure_is : Try(Str, Input.Failure), Str, Str -> Bool
failure_is = |result, expected_code, expected_field| match result {
    Ok(_) => Bool.False
    Err(failure) => {
        field = match failure.field {
            Absent => ""
            Present(operand) => operand
        }
        failure.code == expected_code and field == expected_field
    }
}

# Fifteen golden submissions from the merged input contract.
expect success_is(Input.evaluate("add", " 0002 ", "-0"), "2")
expect success_is(Input.evaluate("subtract", "3", "5"), "-2")
expect success_is(Input.evaluate("multiply", "-8", "7"), "-56")
expect success_is(Input.evaluate("divide", "-7", "3"), "-2")
expect success_is(Input.evaluate("divide", "7", "-3"), "-2")
expect failure_is(Input.evaluate("divide", "0", "0"), "division_by_zero", "")
expect success_is(Input.evaluate("add", "999999999", "1"), "1000000000")
expect failure_is(Input.evaluate("add", "1000000000", "1"), "result_out_of_range", "")
expect failure_is(Input.evaluate("add", "-1000000001", "1"), "operand_out_of_range", "left")
expect failure_is(Input.evaluate("add", "1", "1e2"), "invalid_operand", "right")
expect success_is(Input.evaluate("add", "00000000000000000000000000000000", "1"), "1")
expect failure_is(Input.evaluate("add", "000000000000000000000000000000000", "1"), "operand_too_long", "left")
expect failure_is(Input.evaluate("add", "1000000001x", "1"), "invalid_operand", "left")
expect failure_is(Input.evaluate("add", "1000000001", "1e2"), "operand_out_of_range", "left")
expect failure_is(Input.evaluate("power", "1e2", "x"), "invalid_operation", "")

expect success_is(Input.evaluate("divide", "-1", "3"), "0")
expect failure_is(Input.evaluate("add", "+1", "2"), "invalid_operand", "left")
expect success_is(Input.evaluate("add", "\t2\r\n", "3"), "5")

expect failure_is(Input.evaluate("add", "ééééééééééééééééé", "1"), "operand_too_long", "left")
