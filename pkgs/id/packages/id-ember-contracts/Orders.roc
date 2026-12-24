## A linear workshop order board, separate from production and persistence.
Orders := {}.{
    Project := [Lanterns, Pump, Observatory].{}
    Progress := [NewWorkshop, LanternsDone, PumpDone, OrdersDone].{}
    Spec := { project : Project, label : Str, ingots : U64, merit : U64 }.{}
    Receipt := { progress : Progress, remaining : U64, used : U64, merit : U64 }.{}
    Failure := [Finished, OutOfOrder, Shortfall(U64)].{}

    start : {} -> Progress
    start = |_| Progress.NewWorkshop

    next : Progress -> List(Spec)
    next = |progress| match progress {
        Progress.NewWorkshop => [{ project: Project.Lanterns, label: "Harbor lanterns", ingots: 5, merit: 2 }]
        Progress.LanternsDone => [{ project: Project.Pump, label: "Village water pump", ingots: 12, merit: 5 }]
        Progress.PumpDone => [{ project: Project.Observatory, label: "Hilltop observatory", ingots: 20, merit: 9 }]
        Progress.OrdersDone => []
    }

    score : Progress -> U64
    score = |progress| match progress {
        Progress.NewWorkshop => 0
        Progress.LanternsDone => 2
        Progress.PumpDone => 7
        Progress.OrdersDone => 16
    }

    ## Refusal returns no modified stock or progress.
    fulfill : Progress, Project, U64 -> Try(Receipt, Failure)
    fulfill = |progress, project, stored| match next(progress) {
        [spec] => {
            if project_code(project) != project_code(spec.project) { Err(Failure.OutOfOrder) }
            else if stored < spec.ingots { Err(Failure.Shortfall(spec.ingots - stored)) }
            else {
                new_progress = match project {
                    Project.Lanterns => Progress.LanternsDone
                    Project.Pump => Progress.PumpDone
                    Project.Observatory => Progress.OrdersDone
                }
                Ok({ progress: new_progress, remaining: stored - spec.ingots, used: spec.ingots, merit: spec.merit })
            }
        }
        _ => Err(Failure.Finished)
    }
}

project_code : Orders.Project -> U64
project_code = |project| match project {
    Orders.Project.Lanterns => 0
    Orders.Project.Pump => 1
    Orders.Project.Observatory => 2
}
