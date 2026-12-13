import ComponentWorld
import Entities
import Fixed
import Kinematics

## One bounded frame over caller-selected bodies. No host clock or effects.
MotionBatch := {}.{
    Control := { handle : Entities.Handle, acceleration : Kinematics.Vec2 }.{}
    Failure := [
        OverBudget, NegativeDuration, Duplicate(U64), Stale(U64),
        MissingBody(U64), Overflow(U64), UnexpectedCapacity(U64),
    ].{}

    ## Apply one control per entity, in input order. Leave unselected
    ## bodies alone. On the first error do not expose a partial successor.
    ## Both the caller's limit and the SDK cap of 4,096 controls apply.
    step : ComponentWorld(Kinematics.Body), List(Control), Fixed, U64 -> Try(ComponentWorld(Kinematics.Body), Failure)
    step = |world, controls, duration, max_controls| {
        limit = if max_controls < 4096 { max_controls } else { 4096 }
        if List.len(controls) > limit { Err(Failure.OverBudget) }
        else if Fixed.to_raw(duration) < 0 { Err(Failure.NegativeDuration) }
        else {
            result = List.fold_until(controls, Ok({ world: world, seen: Set.empty() }), |progress, control| match progress {
                Err(reason) => Break(Err(reason))
                Ok(frame) => {
                    id = control.handle.id
                    if Set.contains(frame.seen, id) { Break(Err(Failure.Duplicate(id))) }
                    else {
                        match advance(frame.world, control, duration) {
                            Err(reason) => Break(Err(reason))
                            Ok(next) => Continue(Ok({ world: next, seen: Set.insert(frame.seen, id) }))
                        }
                    }
                }
            })
            match result {
                Err(reason) => Err(reason)
                Ok(frame) => Ok(frame.world)
            }
        }
    }

    advance : ComponentWorld(Kinematics.Body), Control, Fixed -> Try(ComponentWorld(Kinematics.Body), Failure)
    advance = |world, control, duration| {
        id = control.handle.id
        match ComponentWorld.get(world, control.handle) {
            Err(Stale) => Err(Failure.Stale(id))
            Err(Missing) => Err(Failure.MissingBody(id))
            Ok(body) => match Kinematics.step(body, control.acceleration, duration) {
                Err(NegativeDuration) => Err(Failure.NegativeDuration)
                Err(Overflow) => Err(Failure.Overflow(id))
                Ok(next) => match ComponentWorld.put(world, control.handle, next) {
                    Err(Stale) => Err(Failure.Stale(id))
                    Err(Full) => Err(Failure.UnexpectedCapacity(id))
                    Ok(updated) => Ok(updated)
                }
            }
        }
    }
}
