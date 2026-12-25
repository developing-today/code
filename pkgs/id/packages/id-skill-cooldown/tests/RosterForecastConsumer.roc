import skill.Roster

RosterForecastConsumer := {}.{}

fixture : Try(Roster.State, Roster.Failure)
fixture = {
    dash : Roster.Spec
    dash = { id: "dash", capacity: 2, delay: 3 }
    pulse : Roster.Spec
    pulse = { id: "pulse", capacity: 1, delay: 5 }
    Roster.start([dash, pulse])
}

expect {
    match fixture {
        Err(_) => Bool.False
        Ok(roster) => match Roster.spend(roster, "dash") {
            Err(_) => Bool.False
            Ok(after) => match (Roster.ticks_until(after, "dash", 2), Roster.ticks_until(after, "pulse", 1)) {
                (Ok(dash), Ok(pulse)) => dash == 3 and pulse == 0
                _ => Bool.False
            }
        }
    }
}

expect {
    match fixture {
        Err(_) => Bool.False
        Ok(roster) => match Roster.ticks_until(roster, "glide", 1) {
            Err(Roster.ForecastFailure.UnknownAbility) => Bool.True
            _ => Bool.False
        }
    }
}

expect {
    match fixture {
        Err(_) => Bool.False
        Ok(roster) => match Roster.ticks_until(roster, "pulse", 2) {
            Err(Roster.ForecastFailure.AboveCapacity) => Bool.True
            _ => Bool.False
        }
    }
}
