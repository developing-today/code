# Research Supplement: Codd (1970) -- A Relational Model of Data for Large Shared Data Banks

- **Batch / Track / Cells**: `21513-b437` / Track A / `A580-A582`
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - E. F. Codd, "A Relational Model of Data for Large Shared Data Banks", _Communications of the ACM_, Vol. 13, No. 6, June 1970, pp. 377-387 (`https://doi.org/10.1145/362384.362685`)
  - University of Pennsylvania archive PDF: `https://www.engineering.upenn.edu/~zives/03f/cis550/codd.pdf`

## 1. Data Independence and Representation Failures

Codd (1970) motivates the relational model by identifying three forms of application fragility in network and hierarchical database systems where user programs depend on internal physical storage layout:

1. **Ordering Dependence**: Programs break when the physical sort order of stored elements changes (for example, switching from part-number order to project-number order).
2. **Indexing Dependence**: Programs that explicitly navigate secondary indices fail when indices are added, removed, or rebuilt to tune query workload performance.
3. **Access Path Dependence**: Tree-structured and network-structured databases bind queries to fixed parent-child pointer paths; restructuring a hierarchy invalidates existing traversal logic.

Protecting application code from internal representation changes requires exposing a logical model devoid of physical pointers, hash-addressing assumptions, and mandatory ordering lists.

## 2. Mathematical Relations, Relationships, and Normalization

- **N-ary Relations**: Given domains $S_1, S_2, ..., S_n$ (not necessarily distinct), a relation $R$ is a set of $n$-tuples where each element $i$ is drawn from $S_i$. Because a relation is a mathematical set, rows are unordered and duplicate tuples do not exist.
- **Domain-Unordered Relationships**: To relieve users from tracking positional column indices, Codd distinguishes domain-ordered relations from domain-unordered _relationships_, where each column (role) carries a distinct name within the relation.
- **Primary Keys and Foreign Keys**: A primary key is a minimal non-redundant combination of domains whose values uniquely identify each tuple. A foreign key is a domain (or combination) in one relation whose values match primary key values in another relation, establishing cross-relation links purely by value rather than physical address.
- **Normalization (First Normal Form)**: Relations may initially contain _nonsimple_ (relation-valued) domains, such as a nested `salary history` relation inside `employee`. Codd defines an elimination procedure -- normalization -- that flattens nested nonsimple domains into separate simple-domain relations linked by primary keys, provided the graph of nonsimple domains forms a collection of trees and no primary key contains a nonsimple domain. Normalized relations map cleanly to uniform two-dimensional arrays and eliminate pointer-based navigation.

## 3. Universal Data Sublanguage, Operations, Redundancy, and Consistency

- **Predicate Calculus Foundation**: Normalizing all stored relations enables a universal data sublanguage grounded in first-order predicate calculus, separating declarative query intent from physical execution plans.
- **Relational Operations**: Codd defines core algebraic operations over relations -- including permutation, projection, join (natural join and tie-breaking considerations), composition, and restriction -- enabling derived views without mutating base storage.
- **Redundancy and Consistency**: Strong redundancy occurs when a relation in a collection is derivable from other relations via relational operations. Maintaining a controlled distinction between base relations and derivable views simplifies integrity enforcement and prevents update anomalies across shared data banks.

## 4. Verification & Handoff Notes

- Docs-only additive supplement; `compiled_by_producer: false`.
- Integrator verification: check ASCII cleanliness, confirm primary source URLs resolve, and run repository markdown/doc checks if configured.
