import witness.Witness

Consumer := {}.{}

# Call the published wrapper from a separate package; a successful import or
# a dependency's own expects alone cannot establish that this consumer ran.
expect Witness.decimal_calculator("multiply -6 7") and !Witness.decimal_calculator("multiply 6 7")
expect Witness.programmer_expression("7fffffff + 1") and !Witness.programmer_expression("1 + 1")
expect Witness.exact_temperature("32.001 F -> K") and !Witness.exact_temperature("32 F -> K")
expect Witness.below_zero_refusal("-0.001 K -> C") and !Witness.below_zero_refusal("0 K -> C")
expect Witness.go_two_pass_scoring(["A9", "J1", "pass", "PASS"]) and !Witness.go_two_pass_scoring(["A9"])
expect Witness.reversi_legal_and_score("D3") and !Witness.reversi_legal_and_score("D4")
expect Witness.snake_seeded_growth(["east", "south"]) and !Witness.snake_seeded_growth([])
expect Witness.pong_terminal(List.repeat("hold up", 20)) and !Witness.pong_terminal([])
expect Witness.dice_scorecard(["roll", "score five-alike", "roll", "score chance"]) and !Witness.dice_scorecard([])
expect Witness.icalendar_folded_semantics("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaé, note;") and !Witness.icalendar_folded_semantics("short")
expect Witness.pig_audited_win(Witness.pig_moves) and !Witness.pig_audited_win([])
expect Witness.pig_terminal_refusal(List.append(Witness.pig_moves, "roll")) and !Witness.pig_terminal_refusal(Witness.pig_moves)
expect Witness.breaker_two_bricks(List.repeat("right", 10)) and !Witness.breaker_two_bricks([])
