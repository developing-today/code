import calc.Arithmetic

Consumer := {}.{}

## These signatures must remain usable through the package URL, not merely
## from the Arithmetic module that declares the nominal types.
add : Arithmetic.Operation
add = Arithmetic.Operation.Add

divide : Arithmetic.Operation
divide = Arithmetic.Operation.Divide

zero_error : Try(I64, Arithmetic.ArithmeticError)
zero_error = Arithmetic.eval(divide, 7, 0)

expect match Arithmetic.eval(add, 5, 7) {
    Ok(12) => Bool.True
    _ => Bool.False
}

expect match zero_error {
    Err(Arithmetic.ArithmeticError.DivisionByZero) => Bool.True
    _ => Bool.False
}
