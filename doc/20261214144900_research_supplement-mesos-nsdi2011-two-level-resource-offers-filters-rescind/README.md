# Research Supplement: Mesos (NSDI 2011) -- Two-Level Scheduling, Resource Offers & Fault Tolerance

- **Batch**: `21513-b162` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A214`-`A216`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Mesos: A Platform for Fine-Grained Resource Sharing in the Data Center](https://www.usenix.org/event/nsdi11/tech/full_papers/Hindman.pdf) (Benjamin Hindman et al., UC Berkeley, NSDI 2011), analyzing how Mesos shares commodity clusters across heterogeneous frameworks (such as Hadoop, MPI/Torque, and Spark) without imposing a monolithic global task scheduler.

## 2. Two-Level Scheduling & Resource Offers (`A214`)

- **Thin sharing layer**: Mesos splits scheduling into two levels: a **master** process that decides _how many_ resources to allocate to each framework according to an organizational policy (such as fair sharing), and per-framework **schedulers** that decide _which_ tasks to launch on slave daemons.
- **Resource offers**: Rather than encoding every framework's placement and locality constraints inside the master, the master sends each framework a **resource offer** -- a list of currently free resources across multiple slaves. Frameworks accept offers matching their locality or hardware needs and reject those that do not.
- **Avoiding per-framework data silos**: Fine-grained sharing improves cluster utilization, lets diverse frameworks evolve independently (the paper introduced Spark alongside Hadoop and Torque/MPI ports), and avoids duplicating datasets across statically partitioned clusters.

## 3. Filters, Offer Rescinding & Responsiveness (`A215`)

- **Rejection filters**: To avoid wasted round trips where the master repeatedly offers unsuitable nodes, frameworks can install **filters** telling the master to skip specific resources they cannot use.
- **Offer rescinding**: Because a framework is charged for resources only while holding or using them -- and because holding offers stalls other frameworks -- if a framework fails to respond to an offer within a timeout, Mesos **rescinds** the offer and re-offers those resources to other frameworks. This creates a strong incentive for frameworks to respond quickly and filter unsuitable nodes.

## 4. Scalability & Fault Tolerance (`A216`)

- **Soft-state master with ZooKeeper**: Implemented in roughly 10,000 lines of C++ and evaluated up to 50,000 emulated nodes, Mesos uses ZooKeeper for master leader election and fault tolerance, reconstructing cluster state from heartbeats of running slaves and framework schedulers.
- **Standby framework schedulers**: To survive framework scheduler failures, Mesos allows a framework to register multiple schedulers so the master can notify a standby scheduler to take over on failure; frameworks remain responsible for sharing their own internal scheduler state across replicas.

## 5. Actionable Engineering Takeaways

1. **Keep cluster resource managers policy-thin when workloads diverge**: Pushing domain-specific placement logic (data locality, gang scheduling) to framework schedulers keeps the core allocator simple and evolvable.
2. **Pair optimistic offers with timeouts and filters**: Offer-based allocators require strict offer-rescind timeouts and rejection filters to prevent slow clients from starving the cluster.
3. **Design master state as reconstructible soft state**: Rebuilding allocation state from agent and scheduler heartbeats simplifies leader failover.

## 6. References

- [Mesos: A Platform for Fine-Grained Resource Sharing in the Data Center (NSDI 2011)](https://www.usenix.org/event/nsdi11/tech/full_papers/Hindman.pdf)
- **Thin sharing layer**: Mesos splits scheduling into two levels: a **master** process that decides _how many_ resources to allocate to each framework according to an organizational policy (such as fair sharing), and per-framework **schedulers** that decide _which_ tasks to launch on slave daemons.
