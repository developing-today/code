//! Pure v1 schema lenses: reversible, hashed projections between JSON
//! record shapes.
//!
//! A plan's steps rename, wrap, add with a default, remove, convert through
//! a one-to-one table, hoist out of or plunge into a nested object, run a
//! nested plan inside one object or every object of an array, and unwrap a
//! one-element array.
//!
//! This does not select a schema, verify signatures, or write graph records.

use serde_json::Value;

const MAX_FIELD_BYTES: usize = 128;
const RENAME_DOMAIN: &[u8] = b"id.schema-lens.rename.v1\0";

/// Refusal from a top-level rename declaration or projection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenameError {
    /// A field name is empty, too long, or contains controls.
    InvalidField,
    /// Both sides name the same field.
    IdenticalFields,
    /// A root JSON object is required.
    NotAnObject,
    /// The field for this direction does not exist.
    MissingSource,
    /// Applying the lens would overwrite an existing field.
    DestinationExists,
}

/// A reversible top-level field rename. Field identities are exact UTF-8.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameLens {
    old: String,
    new: String,
}

impl RenameLens {
    /// # Errors
    /// Refuses invalid names and identical source and destination.
    pub fn new(old: &str, new: &str) -> Result<Self, RenameError> {
        if !valid_field(old) || !valid_field(new) {
            return Err(RenameError::InvalidField);
        }
        if old == new {
            return Err(RenameError::IdenticalFields);
        }
        Ok(Self {
            old: old.to_owned(),
            new: new.to_owned(),
        })
    }

    /// Declared source field name.
    #[must_use]
    pub fn old_field(&self) -> &str {
        &self.old
    }

    /// Declared destination field name.
    #[must_use]
    pub fn new_field(&self) -> &str {
        &self.new
    }

    /// Ordered BLAKE3 identity of the declaration, not its input.
    #[must_use]
    pub fn lens_hash(&self) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new();
        hasher.update(RENAME_DOMAIN);
        for field in [&self.old, &self.new] {
            hasher.update(&(field.len() as u64).to_be_bytes());
            hasher.update(field.as_bytes());
        }
        *hasher.finalize().as_bytes()
    }

    /// Read an old object as the new shape without touching its source bytes.
    ///
    /// # Errors
    /// Refuses non-objects, missing source fields and collisions.
    pub fn project(&self, input: &Value) -> Result<Value, RenameError> {
        rename(input, &self.old, &self.new)
    }

    /// Apply a projected edit back into the old shape without writing it.
    ///
    /// # Errors
    /// Refuses non-objects, missing source fields and collisions.
    pub fn reverse(&self, input: &Value) -> Result<Value, RenameError> {
        rename(input, &self.new, &self.old)
    }
}

fn valid_field(field: &str) -> bool {
    !field.is_empty() && field.len() <= MAX_FIELD_BYTES && !field.chars().any(char::is_control)
}

const WRAP_DOMAIN: &[u8] = b"id.schema-lens.wrap.v1\0";

/// Refusal from wrapping or unwrapping one root field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WrapError {
    /// Field and wrapper must be different valid names.
    InvalidDeclaration,
    /// A root JSON object is required.
    NotAnObject,
    /// The field or wrapper for this direction is absent.
    MissingSource,
    /// The destination already exists.
    DestinationExists,
    /// The wrapper is not an object containing exactly the declared field.
    InvalidWrapper,
}

/// Move a root field into a new single-member object and back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrapLens {
    field: String,
    wrapper: String,
}

impl WrapLens {
    /// # Errors
    /// Refuses identical names, empty names, controls and overlong UTF-8 names.
    pub fn new(field: &str, wrapper: &str) -> Result<Self, WrapError> {
        if field == wrapper || !valid_field(field) || !valid_field(wrapper) {
            return Err(WrapError::InvalidDeclaration);
        }
        Ok(Self {
            field: field.to_owned(),
            wrapper: wrapper.to_owned(),
        })
    }

    /// Declared inner field name.
    #[must_use]
    pub fn field(&self) -> &str {
        &self.field
    }

    /// Declared outer wrapper field name.
    #[must_use]
    pub fn wrapper(&self) -> &str {
        &self.wrapper
    }

    /// Ordered content identity, domain-separated from renames.
    #[must_use]
    pub fn lens_hash(&self) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new();
        hasher.update(WRAP_DOMAIN);
        for name in [&self.field, &self.wrapper] {
            hasher.update(&(name.len() as u64).to_be_bytes());
            hasher.update(name.as_bytes());
        }
        *hasher.finalize().as_bytes()
    }

    /// Wrap a field without changing the input.
    ///
    /// # Errors
    /// Refuses missing fields, collisions and non-object inputs.
    pub fn project(&self, input: &Value) -> Result<Value, WrapError> {
        let fields = input.as_object().ok_or(WrapError::NotAnObject)?;
        self.validate_wrap_fields(fields)?;
        let mut output = fields.clone();
        self.wrap_fields(&mut output)?;
        Ok(Value::Object(output))
    }

    /// Unwrap the projected payload, including edits inside the named field.
    ///
    /// # Errors
    /// Refuses missing or malformed wrappers and collisions. In particular,
    /// extra wrapper members cannot be dropped by the inverse.
    pub fn reverse(&self, input: &Value) -> Result<Value, WrapError> {
        let fields = input.as_object().ok_or(WrapError::NotAnObject)?;
        self.validate_unwrap_fields(fields)?;
        let mut output = fields.clone();
        self.unwrap_fields(&mut output)?;
        Ok(Value::Object(output))
    }

    fn validate_wrap_fields(
        &self,
        fields: &serde_json::Map<String, Value>,
    ) -> Result<(), WrapError> {
        if !fields.contains_key(&self.field) {
            return Err(WrapError::MissingSource);
        }
        if fields.contains_key(&self.wrapper) {
            return Err(WrapError::DestinationExists);
        }
        Ok(())
    }

    fn wrap_fields(&self, fields: &mut serde_json::Map<String, Value>) -> Result<(), WrapError> {
        self.validate_wrap_fields(fields)?;
        let payload = fields.remove(&self.field).ok_or(WrapError::MissingSource)?;
        let mut wrapper = serde_json::Map::new();
        wrapper.insert(self.field.clone(), payload);
        fields.insert(self.wrapper.clone(), Value::Object(wrapper));
        Ok(())
    }

    fn validate_unwrap_fields(
        &self,
        fields: &serde_json::Map<String, Value>,
    ) -> Result<(), WrapError> {
        let wrapper = fields.get(&self.wrapper).ok_or(WrapError::MissingSource)?;
        if fields.contains_key(&self.field) {
            return Err(WrapError::DestinationExists);
        }
        let wrapper = wrapper.as_object().ok_or(WrapError::InvalidWrapper)?;
        if wrapper.len() != 1 || !wrapper.contains_key(&self.field) {
            return Err(WrapError::InvalidWrapper);
        }
        Ok(())
    }

    fn unwrap_fields(&self, fields: &mut serde_json::Map<String, Value>) -> Result<(), WrapError> {
        self.validate_unwrap_fields(fields)?;
        let Some(Value::Object(mut wrapper)) = fields.remove(&self.wrapper) else {
            return Err(WrapError::InvalidWrapper);
        };
        let payload = wrapper
            .remove(&self.field)
            .ok_or(WrapError::InvalidWrapper)?;
        fields.insert(self.field.clone(), payload);
        Ok(())
    }
}

const MAX_RENAME_STEPS: usize = 32;
const CHAIN_DOMAIN: &[u8] = b"id.schema-lens.rename-chain.v1\0";

/// Why a chain cannot be built or applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenameChainError {
    /// A chain must have between one and 32 steps.
    InvalidLength,
    /// The input is not a JSON object.
    NotAnObject,
    /// A step refused. Its index always refers to the declared forward order.
    Step {
        /// Index of the refusing step, in declared forward order.
        index: usize,
        /// Why the step refused.
        reason: RenameError,
    },
}

/// Ordered composition of reversible root-field renames.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameChain {
    steps: Vec<RenameLens>,
}

impl RenameChain {
    /// # Errors
    /// Refuses empty chains and chains with more than 32 steps.
    pub fn new(steps: Vec<RenameLens>) -> Result<Self, RenameChainError> {
        if steps.is_empty() || steps.len() > MAX_RENAME_STEPS {
            return Err(RenameChainError::InvalidLength);
        }
        Ok(Self { steps })
    }

    /// Ordered rename steps in forward declaration order.
    #[must_use]
    pub fn steps(&self) -> &[RenameLens] {
        &self.steps
    }

    /// Number of rename steps in the chain.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.steps.len()
    }

    /// Always `false` for valid chains; provided alongside [`Self::len`].
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// Content identity of the exact ordered chain, separate from a single lens.
    #[must_use]
    pub fn chain_hash(&self) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new();
        hasher.update(CHAIN_DOMAIN);
        hasher.update(&(self.steps.len() as u64).to_be_bytes());
        for lens in &self.steps {
            hasher.update(&lens.lens_hash());
        }
        *hasher.finalize().as_bytes()
    }

    /// Apply the declared order to a new object.
    ///
    /// # Errors
    /// Refuses non-objects and names the first rejected step. Input is unchanged.
    pub fn project(&self, input: &Value) -> Result<Value, RenameChainError> {
        apply_chain(input, self.steps.iter().enumerate(), false)
    }

    /// Undo a projection in reverse order, retaining edits to renamed values.
    ///
    /// # Errors
    /// Refuses non-objects and names the first rejected step. Input is unchanged.
    pub fn reverse(&self, input: &Value) -> Result<Value, RenameChainError> {
        apply_chain(input, self.steps.iter().enumerate().rev(), true)
    }
}

fn apply_chain<'a>(
    input: &Value,
    steps: impl Iterator<Item = (usize, &'a RenameLens)>,
    reverse: bool,
) -> Result<Value, RenameChainError> {
    // Clone once. A failure drops only this intermediate view.
    let mut output = input
        .as_object()
        .ok_or(RenameChainError::NotAnObject)?
        .clone();
    for (index, lens) in steps {
        let (from, to) = if reverse {
            (&lens.new, &lens.old)
        } else {
            (&lens.old, &lens.new)
        };
        rename_fields(&mut output, from, to)
            .map_err(|reason| RenameChainError::Step { index, reason })?;
    }
    Ok(Value::Object(output))
}

fn rename(input: &Value, from: &str, to: &str) -> Result<Value, RenameError> {
    let fields = input.as_object().ok_or(RenameError::NotAnObject)?;
    if !fields.contains_key(from) {
        return Err(RenameError::MissingSource);
    }
    if fields.contains_key(to) {
        return Err(RenameError::DestinationExists);
    }
    let mut output = fields.clone();
    rename_fields(&mut output, from, to)?;
    Ok(Value::Object(output))
}

fn rename_fields(
    fields: &mut serde_json::Map<String, Value>,
    from: &str,
    to: &str,
) -> Result<(), RenameError> {
    if !fields.contains_key(from) {
        return Err(RenameError::MissingSource);
    }
    if fields.contains_key(to) {
        return Err(RenameError::DestinationExists);
    }
    let field = fields.remove(from).ok_or(RenameError::MissingSource)?;
    fields.insert(to.to_owned(), field);
    Ok(())
}

const PLAN_DOMAIN: &[u8] = b"id.schema-lens.plan.v1\0";

/// One reversible operation in a schema projection plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaStep {
    /// Rename one root field.
    Rename(RenameLens),
    /// Move one root field into a new single-member object.
    Wrap(WrapLens),
    /// Add a root field with a default; the inverse drops it.
    Add(AddLens),
    /// Drop a root field; the inverse restores it with a default.
    Remove(RemoveLens),
    /// Map one root field's value through a bijective table.
    Convert(ConvertLens),
    /// Move a field out of a nested object to the root.
    Hoist(HoistLens),
    /// Move a root field into an existing nested object.
    Plunge(PlungeLens),
    /// Run a whole plan inside one nested object.
    In(InLens),
    /// Run a whole plan inside every object of one array.
    Map(MapLens),
    /// Replace a one-element array with its element; the inverse wraps it.
    Head(HeadLens),
}

impl SchemaStep {
    /// Domain-separated content hash of this step's lens.
    #[must_use]
    pub fn lens_hash(&self) -> [u8; 32] {
        match self {
            Self::Rename(lens) => lens.lens_hash(),
            Self::Wrap(lens) => lens.lens_hash(),
            Self::Add(lens) => lens.lens_hash(),
            Self::Remove(lens) => lens.lens_hash(),
            Self::Convert(lens) => lens.lens_hash(),
            Self::Hoist(lens) => lens.lens_hash(),
            Self::Plunge(lens) => lens.lens_hash(),
            Self::In(lens) => lens.lens_hash(),
            Self::Map(lens) => lens.lens_hash(),
            Self::Head(lens) => lens.lens_hash(),
        }
    }

    /// Whether this step is a [`Self::Rename`].
    #[must_use]
    pub const fn is_rename(&self) -> bool {
        matches!(self, Self::Rename(_))
    }

    /// Whether this step is a [`Self::Wrap`].
    #[must_use]
    pub const fn is_wrap(&self) -> bool {
        matches!(self, Self::Wrap(_))
    }
}

/// The operation-specific cause of a step refusal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaStepError {
    /// The rename could not be applied.
    Rename(RenameError),
    /// The wrap could not be applied.
    Wrap(WrapError),
    /// An add, remove, convert, hoist or plunge could not be applied, or
    /// an `in` step's field is missing or not an object.
    Field(FieldLensError),
    /// A step of an `in` step's nested plan refused, or the nested plan of
    /// an `in` or `map` step could not be decoded.
    In(Box<SchemaPlanError>),
    /// A `map` step's nested plan refused one array element.
    Map {
        /// The element's index in the array.
        element: usize,
        /// Why; [`SchemaPlanError::NotAnObject`] for an element that is
        /// not an object.
        error: Box<SchemaPlanError>,
    },
}

/// Why a mixed schema lens plan could not be constructed or run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaPlanError {
    /// The plan must contain between one and 32 operations.
    InvalidLength,
    /// A root JSON object is required.
    NotAnObject,
    /// The refusing operation's index in the declared forward order.
    Step {
        /// Index of the refusing operation, in declared forward order.
        index: usize,
        /// Why the operation refused.
        reason: SchemaStepError,
    },
}

/// Bounded, ordered composition of reversible schema steps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaPlan {
    steps: Vec<SchemaStep>,
}

impl SchemaPlan {
    /// # Errors
    /// Refuses empty plans and plans with more than 32 steps.
    pub fn new(steps: Vec<SchemaStep>) -> Result<Self, SchemaPlanError> {
        if steps.is_empty() || steps.len() > MAX_RENAME_STEPS {
            return Err(SchemaPlanError::InvalidLength);
        }
        Ok(Self { steps })
    }

    /// Ordered operations in forward declaration order.
    #[must_use]
    pub fn steps(&self) -> &[SchemaStep] {
        &self.steps
    }

    /// Number of operations in the plan.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.steps.len()
    }

    /// Always `false` for valid plans; provided alongside [`Self::len`].
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// Content identity of the exact ordered plan.
    #[must_use]
    pub fn plan_hash(&self) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new();
        hasher.update(PLAN_DOMAIN);
        hasher.update(&(self.steps.len() as u64).to_be_bytes());
        for step in &self.steps {
            hasher.update(&step.lens_hash());
        }
        *hasher.finalize().as_bytes()
    }

    /// How deeply `in` and `map` steps nest: 1 for a plan with none.
    #[must_use]
    pub fn depth(&self) -> usize {
        1 + self
            .steps
            .iter()
            .map(|step| match step {
                SchemaStep::In(lens) => lens.plan.depth(),
                SchemaStep::Map(lens) => lens.plan.depth(),
                _ => 0,
            })
            .max()
            .unwrap_or(0)
    }

    /// Apply the declared order without changing the input.
    ///
    /// # Errors
    /// Refuses non-objects and returns the first step failure.
    pub fn project(&self, input: &Value) -> Result<Value, SchemaPlanError> {
        apply_plan(input, &self.steps, false)
    }

    /// Apply each inverse in reverse order without changing the input.
    ///
    /// # Errors
    /// Refuses non-objects and returns the first step failure.
    pub fn reverse(&self, input: &Value) -> Result<Value, SchemaPlanError> {
        apply_plan(input, &self.steps, true)
    }
}

fn apply_plan(
    input: &Value,
    steps: &[SchemaStep],
    reverse: bool,
) -> Result<Value, SchemaPlanError> {
    let mut fields = input
        .as_object()
        .ok_or(SchemaPlanError::NotAnObject)?
        .clone();
    run_steps(&mut fields, steps, reverse)?;
    Ok(Value::Object(fields))
}

/// Runs `steps` over one object in place, forward in declared order or
/// each inverse in reverse order.
fn run_steps(
    fields: &mut serde_json::Map<String, Value>,
    steps: &[SchemaStep],
    reverse: bool,
) -> Result<(), SchemaPlanError> {
    let run = |fields: &mut serde_json::Map<String, Value>, index: usize, step: &SchemaStep| {
        run_step(fields, step, reverse).map_err(|reason| SchemaPlanError::Step { index, reason })
    };
    if reverse {
        for (index, step) in steps.iter().enumerate().rev() {
            run(fields, index, step)?;
        }
    } else {
        for (index, step) in steps.iter().enumerate() {
            run(fields, index, step)?;
        }
    }
    Ok(())
}

fn run_step(
    fields: &mut serde_json::Map<String, Value>,
    step: &SchemaStep,
    reverse: bool,
) -> Result<(), SchemaStepError> {
    match step {
        SchemaStep::Rename(lens) => {
            let (from, to) = if reverse {
                (&lens.new, &lens.old)
            } else {
                (&lens.old, &lens.new)
            };
            rename_fields(fields, from, to).map_err(SchemaStepError::Rename)
        }
        SchemaStep::Wrap(lens) if reverse => {
            lens.unwrap_fields(fields).map_err(SchemaStepError::Wrap)
        }
        SchemaStep::Wrap(lens) => lens.wrap_fields(fields).map_err(SchemaStepError::Wrap),
        SchemaStep::Add(lens) if reverse => {
            take_field(fields, &lens.field).map_err(SchemaStepError::Field)
        }
        SchemaStep::Add(lens) => {
            insert_field(fields, &lens.field, &lens.default).map_err(SchemaStepError::Field)
        }
        SchemaStep::Remove(lens) if reverse => {
            insert_field(fields, &lens.field, &lens.default).map_err(SchemaStepError::Field)
        }
        SchemaStep::Remove(lens) => take_field(fields, &lens.field).map_err(SchemaStepError::Field),
        SchemaStep::Convert(lens) => lens
            .convert_fields(fields, reverse)
            .map_err(SchemaStepError::Field),
        SchemaStep::Hoist(lens) if reverse => {
            plunge_field(fields, &lens.host, &lens.field).map_err(SchemaStepError::Field)
        }
        SchemaStep::Hoist(lens) => {
            hoist_field(fields, &lens.host, &lens.field).map_err(SchemaStepError::Field)
        }
        SchemaStep::Plunge(lens) if reverse => {
            hoist_field(fields, &lens.host, &lens.field).map_err(SchemaStepError::Field)
        }
        SchemaStep::Plunge(lens) => {
            plunge_field(fields, &lens.host, &lens.field).map_err(SchemaStepError::Field)
        }
        SchemaStep::In(lens) => {
            let inner = fields
                .get_mut(&lens.field)
                .ok_or(SchemaStepError::Field(FieldLensError::MissingSource))?
                .as_object_mut()
                .ok_or(SchemaStepError::Field(FieldLensError::NotAnObject))?;
            run_steps(inner, &lens.plan.steps, reverse)
                .map_err(|error| SchemaStepError::In(Box::new(error)))
        }
        SchemaStep::Map(lens) => {
            let items = fields
                .get_mut(&lens.field)
                .ok_or(SchemaStepError::Field(FieldLensError::MissingSource))?
                .as_array_mut()
                .ok_or(SchemaStepError::Field(FieldLensError::WrongShape))?;
            for (element, item) in items.iter_mut().enumerate() {
                let refused = |error| SchemaStepError::Map {
                    element,
                    error: Box::new(error),
                };
                let inner = item
                    .as_object_mut()
                    .ok_or_else(|| refused(SchemaPlanError::NotAnObject))?;
                run_steps(inner, &lens.plan.steps, reverse).map_err(refused)?;
            }
            Ok(())
        }
        SchemaStep::Head(lens) if reverse => {
            let value = fields
                .get_mut(&lens.field)
                .ok_or(SchemaStepError::Field(FieldLensError::MissingSource))?;
            let element = std::mem::take(value);
            *value = Value::Array(vec![element]);
            Ok(())
        }
        SchemaStep::Head(lens) => {
            let value = fields
                .get_mut(&lens.field)
                .ok_or(SchemaStepError::Field(FieldLensError::MissingSource))?;
            let element = match value {
                Value::Array(items) if items.len() == 1 => items.pop(),
                _ => None,
            }
            .ok_or(SchemaStepError::Field(FieldLensError::WrongShape))?;
            *value = element;
            Ok(())
        }
    }
}

const PLAN_WIRE_FORMAT: &str = "id.schema-lens.plan.v1";
const MAX_PLAN_WIRE_BYTES: usize = 32 * 1024;

/// Why a portable schema plan could not be read or written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanWireError {
    /// The declaration is larger than the format's byte budget.
    TooLarge,
    /// The declaration is not strict version-one JSON.
    InvalidJson,
    /// The declaration names an unsupported format.
    UnsupportedFormat,
    /// The declared number of operations is not between one and 32.
    InvalidLength,
    /// A named operation could not be constructed.
    InvalidStep {
        /// Index of the operation that could not be constructed.
        index: usize,
        /// Why the operation could not be constructed.
        reason: SchemaStepError,
    },
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct PlanWire {
    format: String,
    steps: Vec<WireStep>,
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum WireStep {
    Rename {
        from: String,
        to: String,
    },
    Wrap {
        field: String,
        wrapper: String,
    },
    Add {
        field: String,
        default: Value,
    },
    Remove {
        field: String,
        default: Value,
    },
    Convert {
        field: String,
        pairs: Vec<[Value; 2]>,
    },
    Hoist {
        host: String,
        field: String,
    },
    Plunge {
        host: String,
        field: String,
    },
    In {
        field: String,
        steps: Vec<Self>,
    },
    Map {
        field: String,
        steps: Vec<Self>,
    },
    Head {
        field: String,
    },
}

/// Builds steps from their wire form, naming the first refused step.
fn steps_from_wire(wire: Vec<WireStep>) -> Result<Vec<SchemaStep>, (usize, SchemaStepError)> {
    wire.into_iter()
        .enumerate()
        .map(|(index, step)| step_from_wire(step).map_err(|reason| (index, reason)))
        .collect()
}

fn step_from_wire(step: WireStep) -> Result<SchemaStep, SchemaStepError> {
    match step {
        WireStep::Rename { from, to } => RenameLens::new(&from, &to)
            .map(SchemaStep::Rename)
            .map_err(SchemaStepError::Rename),
        WireStep::Wrap { field, wrapper } => WrapLens::new(&field, &wrapper)
            .map(SchemaStep::Wrap)
            .map_err(SchemaStepError::Wrap),
        WireStep::Add { field, default } => AddLens::new(&field, default)
            .map(SchemaStep::Add)
            .map_err(SchemaStepError::Field),
        WireStep::Remove { field, default } => RemoveLens::new(&field, default)
            .map(SchemaStep::Remove)
            .map_err(SchemaStepError::Field),
        WireStep::Convert { field, pairs } => {
            ConvertLens::new(&field, pairs.into_iter().map(Into::into).collect())
                .map(SchemaStep::Convert)
                .map_err(SchemaStepError::Field)
        }
        WireStep::Hoist { host, field } => HoistLens::new(&host, &field)
            .map(SchemaStep::Hoist)
            .map_err(SchemaStepError::Field),
        WireStep::Plunge { host, field } => PlungeLens::new(&host, &field)
            .map(SchemaStep::Plunge)
            .map_err(SchemaStepError::Field),
        WireStep::In { field, steps } => {
            let nested = |error| SchemaStepError::In(Box::new(error));
            if steps.is_empty() || steps.len() > MAX_RENAME_STEPS {
                return Err(nested(SchemaPlanError::InvalidLength));
            }
            let steps = steps_from_wire(steps)
                .map_err(|(index, reason)| nested(SchemaPlanError::Step { index, reason }))?;
            InLens::new(&field, SchemaPlan { steps })
                .map(SchemaStep::In)
                .map_err(SchemaStepError::Field)
        }
        WireStep::Map { field, steps } => {
            let nested = |error| SchemaStepError::In(Box::new(error));
            if steps.is_empty() || steps.len() > MAX_RENAME_STEPS {
                return Err(nested(SchemaPlanError::InvalidLength));
            }
            let steps = steps_from_wire(steps)
                .map_err(|(index, reason)| nested(SchemaPlanError::Step { index, reason }))?;
            MapLens::new(&field, SchemaPlan { steps })
                .map(SchemaStep::Map)
                .map_err(SchemaStepError::Field)
        }
        WireStep::Head { field } => HeadLens::new(&field)
            .map(SchemaStep::Head)
            .map_err(SchemaStepError::Field),
    }
}

fn step_to_wire(step: &SchemaStep) -> WireStep {
    match step {
        SchemaStep::Rename(lens) => WireStep::Rename {
            from: lens.old.clone(),
            to: lens.new.clone(),
        },
        SchemaStep::Wrap(lens) => WireStep::Wrap {
            field: lens.field.clone(),
            wrapper: lens.wrapper.clone(),
        },
        SchemaStep::Add(lens) => WireStep::Add {
            field: lens.field.clone(),
            default: lens.default.clone(),
        },
        SchemaStep::Remove(lens) => WireStep::Remove {
            field: lens.field.clone(),
            default: lens.default.clone(),
        },
        SchemaStep::Convert(lens) => WireStep::Convert {
            field: lens.field.clone(),
            pairs: lens
                .pairs
                .iter()
                .map(|(old, new)| [old.clone(), new.clone()])
                .collect(),
        },
        SchemaStep::Hoist(lens) => WireStep::Hoist {
            host: lens.host.clone(),
            field: lens.field.clone(),
        },
        SchemaStep::Plunge(lens) => WireStep::Plunge {
            host: lens.host.clone(),
            field: lens.field.clone(),
        },
        SchemaStep::In(lens) => WireStep::In {
            field: lens.field.clone(),
            steps: lens.plan.steps.iter().map(step_to_wire).collect(),
        },
        SchemaStep::Map(lens) => WireStep::Map {
            field: lens.field.clone(),
            steps: lens.plan.steps.iter().map(step_to_wire).collect(),
        },
        SchemaStep::Head(lens) => WireStep::Head {
            field: lens.field.clone(),
        },
    }
}

impl SchemaPlan {
    /// Decode a bounded declarative plan. The caller still selects and
    /// authenticates any applicable plan; successful parsing grants nothing.
    ///
    /// # Errors
    /// Refuses oversized, malformed, unsupported or invalid declarations.
    #[allow(clippy::map_err_ignore)] // intentional discard - see #30150
    pub fn from_json(bytes: &[u8]) -> Result<Self, PlanWireError> {
        if bytes.len() > MAX_PLAN_WIRE_BYTES {
            return Err(PlanWireError::TooLarge);
        }
        let wire: PlanWire =
            serde_json::from_slice(bytes).map_err(|_| PlanWireError::InvalidJson)?;
        if wire.format != PLAN_WIRE_FORMAT {
            return Err(PlanWireError::UnsupportedFormat);
        }
        if wire.steps.is_empty() || wire.steps.len() > MAX_RENAME_STEPS {
            return Err(PlanWireError::InvalidLength);
        }
        let steps = steps_from_wire(wire.steps)
            .map_err(|(index, reason)| PlanWireError::InvalidStep { index, reason })?;
        Ok(Self { steps })
    }

    /// Encode an ordered plan. Its `plan_hash` is the semantic identity,
    /// independent of optional whitespace in an input JSON declaration.
    ///
    /// # Errors
    /// Refuses serialization failure or bytes beyond the format's budget.
    #[allow(clippy::map_err_ignore)] // intentional discard - see #30150
    pub fn to_json(&self) -> Result<Vec<u8>, PlanWireError> {
        let steps = self.steps.iter().map(step_to_wire).collect();
        let bytes = serde_json::to_vec(&PlanWire {
            format: PLAN_WIRE_FORMAT.to_owned(),
            steps,
        })
        .map_err(|_| PlanWireError::InvalidJson)?;
        if bytes.len() > MAX_PLAN_WIRE_BYTES {
            return Err(PlanWireError::TooLarge);
        }
        Ok(bytes)
    }
}

const ADD_DOMAIN: &[u8] = b"id.schema-lens.add.v1\0";
const REMOVE_DOMAIN: &[u8] = b"id.schema-lens.remove.v1\0";
const CONVERT_DOMAIN: &[u8] = b"id.schema-lens.convert.v1\0";
const MAX_DEFAULT_BYTES: usize = 4 * 1024;
const MAX_CONVERT_PAIRS: usize = 64;

/// Refusal from an add, remove or convert declaration or projection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldLensError {
    /// The field name, default or table is not a valid declaration: a bad
    /// name, a default over 4 KiB, a table that is empty, over 64 pairs,
    /// not one-to-one, or maps a value that is not a JSON scalar.
    InvalidDeclaration,
    /// A root JSON object is required.
    NotAnObject,
    /// The field for this direction does not exist.
    MissingSource,
    /// Applying the lens would overwrite an existing field.
    DestinationExists,
    /// The field's value is not in the conversion table for this direction.
    Unmapped,
    /// The field's value is not the shape the step needs: an array for
    /// `map`, a one-element array for `head`.
    WrongShape,
}

/// Add one root field with a default value.
///
/// The inverse drops the field, keeping nothing of an edit to it, because
/// the older shape has no place for it; every other field round-trips
/// exactly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddLens {
    field: String,
    default: Value,
}

impl AddLens {
    /// # Errors
    /// Refuses an invalid name or a default larger than 4 KiB as JSON.
    pub fn new(field: &str, default: Value) -> Result<Self, FieldLensError> {
        check_defaulted(field, &default)?;
        Ok(Self {
            field: field.to_owned(),
            default,
        })
    }

    /// Declared field name.
    #[must_use]
    pub fn field(&self) -> &str {
        &self.field
    }

    /// The value a projection gives the new field.
    #[must_use]
    pub const fn default_value(&self) -> &Value {
        &self.default
    }

    /// Ordered content identity, domain-separated from other lenses and
    /// independent of the key order of an object default.
    #[must_use]
    pub fn lens_hash(&self) -> [u8; 32] {
        defaulted_hash(ADD_DOMAIN, &self.field, &self.default)
    }

    /// Add the field without changing the input.
    ///
    /// # Errors
    /// Refuses non-objects and an input that already has the field.
    pub fn project(&self, input: &Value) -> Result<Value, FieldLensError> {
        let mut fields = root(input)?;
        insert_field(&mut fields, &self.field, &self.default)?;
        Ok(Value::Object(fields))
    }

    /// Drop the field without changing the input.
    ///
    /// # Errors
    /// Refuses non-objects and an input without the field.
    pub fn reverse(&self, input: &Value) -> Result<Value, FieldLensError> {
        let mut fields = root(input)?;
        take_field(&mut fields, &self.field)?;
        Ok(Value::Object(fields))
    }
}

/// Drop one root field.
///
/// The inverse restores it with a declared default, so a record read
/// through the newer shape and written back carries the default, not the
/// value it had; every other field round-trips exactly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveLens {
    field: String,
    default: Value,
}

impl RemoveLens {
    /// # Errors
    /// Refuses an invalid name or a default larger than 4 KiB as JSON.
    pub fn new(field: &str, default: Value) -> Result<Self, FieldLensError> {
        check_defaulted(field, &default)?;
        Ok(Self {
            field: field.to_owned(),
            default,
        })
    }

    /// Declared field name.
    #[must_use]
    pub fn field(&self) -> &str {
        &self.field
    }

    /// The value the inverse restores.
    #[must_use]
    pub const fn default_value(&self) -> &Value {
        &self.default
    }

    /// Ordered content identity, domain-separated from other lenses.
    #[must_use]
    pub fn lens_hash(&self) -> [u8; 32] {
        defaulted_hash(REMOVE_DOMAIN, &self.field, &self.default)
    }

    /// Drop the field without changing the input.
    ///
    /// # Errors
    /// Refuses non-objects and an input without the field.
    pub fn project(&self, input: &Value) -> Result<Value, FieldLensError> {
        let mut fields = root(input)?;
        take_field(&mut fields, &self.field)?;
        Ok(Value::Object(fields))
    }

    /// Restore the field with its default without changing the input.
    ///
    /// # Errors
    /// Refuses non-objects and an input that already has the field.
    pub fn reverse(&self, input: &Value) -> Result<Value, FieldLensError> {
        let mut fields = root(input)?;
        insert_field(&mut fields, &self.field, &self.default)?;
        Ok(Value::Object(fields))
    }
}

/// Map one root field's scalar value through a one-to-one table.
///
/// An example is an enum respelled from `"todo"` to `0`. Values compare
/// as exact JSON, so `1` and `1.0` are different. Because the table is
/// one-to-one, a projection and its inverse round-trip exactly, edits
/// included.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvertLens {
    field: String,
    pairs: Vec<(Value, Value)>,
}

impl ConvertLens {
    /// # Errors
    /// Refuses an invalid name, an empty table or one over 64 pairs, a
    /// value repeated on either side, and arrays or objects in the table.
    pub fn new(field: &str, pairs: Vec<(Value, Value)>) -> Result<Self, FieldLensError> {
        if !valid_field(field) || pairs.is_empty() || pairs.len() > MAX_CONVERT_PAIRS {
            return Err(FieldLensError::InvalidDeclaration);
        }
        for (index, (old, new)) in pairs.iter().enumerate() {
            if !is_scalar(old) || !is_scalar(new) {
                return Err(FieldLensError::InvalidDeclaration);
            }
            let repeated = pairs
                .iter()
                .skip(index + 1)
                .any(|(other_old, other_new)| other_old == old || other_new == new);
            if repeated {
                return Err(FieldLensError::InvalidDeclaration);
            }
        }
        Ok(Self {
            field: field.to_owned(),
            pairs,
        })
    }

    /// Declared field name.
    #[must_use]
    pub fn field(&self) -> &str {
        &self.field
    }

    /// The table as `(older value, newer value)` pairs, in declared order.
    #[must_use]
    pub fn pairs(&self) -> &[(Value, Value)] {
        &self.pairs
    }

    /// Ordered content identity of the field and the table.
    #[must_use]
    pub fn lens_hash(&self) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new();
        hasher.update(CONVERT_DOMAIN);
        hash_name(&mut hasher, &self.field);
        hasher.update(&(self.pairs.len() as u64).to_be_bytes());
        for (old, new) in &self.pairs {
            hash_value(&mut hasher, old);
            hash_value(&mut hasher, new);
        }
        *hasher.finalize().as_bytes()
    }

    /// Map the older value to the newer one without changing the input.
    ///
    /// # Errors
    /// Refuses non-objects, a missing field and a value not in the table.
    pub fn project(&self, input: &Value) -> Result<Value, FieldLensError> {
        let mut fields = root(input)?;
        self.convert_fields(&mut fields, false)?;
        Ok(Value::Object(fields))
    }

    /// Map the newer value back without changing the input.
    ///
    /// # Errors
    /// Refuses non-objects, a missing field and a value not in the table.
    pub fn reverse(&self, input: &Value) -> Result<Value, FieldLensError> {
        let mut fields = root(input)?;
        self.convert_fields(&mut fields, true)?;
        Ok(Value::Object(fields))
    }

    fn convert_fields(
        &self,
        fields: &mut serde_json::Map<String, Value>,
        reverse: bool,
    ) -> Result<(), FieldLensError> {
        let value = fields
            .get_mut(&self.field)
            .ok_or(FieldLensError::MissingSource)?;
        let mapped = self
            .pairs
            .iter()
            .find_map(|(old, new)| {
                let (from, to) = if reverse { (new, old) } else { (old, new) };
                (*from == *value).then(|| to.clone())
            })
            .ok_or(FieldLensError::Unmapped)?;
        *value = mapped;
        Ok(())
    }
}

fn root(input: &Value) -> Result<serde_json::Map<String, Value>, FieldLensError> {
    input
        .as_object()
        .cloned()
        .ok_or(FieldLensError::NotAnObject)
}

fn check_defaulted(field: &str, default: &Value) -> Result<(), FieldLensError> {
    if !valid_field(field) {
        return Err(FieldLensError::InvalidDeclaration);
    }
    // A value that cannot be encoded counts as too large.
    let size = serde_json::to_vec(default).map_or(usize::MAX, |bytes| bytes.len());
    if size > MAX_DEFAULT_BYTES {
        return Err(FieldLensError::InvalidDeclaration);
    }
    Ok(())
}

const fn is_scalar(value: &Value) -> bool {
    !matches!(value, Value::Array(_) | Value::Object(_))
}

fn insert_field(
    fields: &mut serde_json::Map<String, Value>,
    field: &str,
    default: &Value,
) -> Result<(), FieldLensError> {
    if fields.contains_key(field) {
        return Err(FieldLensError::DestinationExists);
    }
    fields.insert(field.to_owned(), default.clone());
    Ok(())
}

fn take_field(
    fields: &mut serde_json::Map<String, Value>,
    field: &str,
) -> Result<(), FieldLensError> {
    fields
        .remove(field)
        .map(|_| ())
        .ok_or(FieldLensError::MissingSource)
}

fn defaulted_hash(domain: &[u8], field: &str, default: &Value) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(domain);
    hash_name(&mut hasher, field);
    hash_value(&mut hasher, default);
    *hasher.finalize().as_bytes()
}

fn hash_name(hasher: &mut blake3::Hasher, name: &str) {
    hasher.update(&(name.len() as u64).to_be_bytes());
    hasher.update(name.as_bytes());
}

/// A type-tagged, length-framed walk of a JSON value with object keys in
/// sorted order, so equal values hash equally whatever their key order.
fn hash_value(hasher: &mut blake3::Hasher, value: &Value) {
    match value {
        Value::Null => {
            hasher.update(&[0]);
        }
        Value::Bool(flag) => {
            hasher.update(&[1, u8::from(*flag)]);
        }
        Value::Number(number) => {
            hasher.update(&[2]);
            hash_name(hasher, &number.to_string());
        }
        Value::String(text) => {
            hasher.update(&[3]);
            hash_name(hasher, text);
        }
        Value::Array(items) => {
            hasher.update(&[4]);
            hasher.update(&(items.len() as u64).to_be_bytes());
            for item in items {
                hash_value(hasher, item);
            }
        }
        Value::Object(members) => {
            hasher.update(&[5]);
            hasher.update(&(members.len() as u64).to_be_bytes());
            let mut keys: Vec<&String> = members.keys().collect();
            keys.sort_unstable();
            for key in keys {
                hash_name(hasher, key);
                if let Some(member) = members.get(key) {
                    hash_value(hasher, member);
                }
            }
        }
    }
}

const HOIST_DOMAIN: &[u8] = b"id.schema-lens.hoist.v1\0";
const PLUNGE_DOMAIN: &[u8] = b"id.schema-lens.plunge.v1\0";
const IN_DOMAIN: &[u8] = b"id.schema-lens.in.v1\0";

/// Deepest a plan may nest through `in` steps, the root plan included.
pub const MAX_PLAN_DEPTH: usize = 4;

/// Move one field out of the object at root field `host` to the root.
///
/// The inverse moves it back. The host object stays, even when the move
/// leaves it empty, so the round trip is exact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoistLens {
    host: String,
    field: String,
}

impl HoistLens {
    /// # Errors
    /// Refuses invalid names and a field named like its host.
    pub fn new(host: &str, field: &str) -> Result<Self, FieldLensError> {
        check_move(host, field)?;
        Ok(Self {
            host: host.to_owned(),
            field: field.to_owned(),
        })
    }

    /// The root field holding the nested object.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The field that moves.
    #[must_use]
    pub fn field(&self) -> &str {
        &self.field
    }

    /// Ordered content identity, domain-separated from [`PlungeLens`].
    #[must_use]
    pub fn lens_hash(&self) -> [u8; 32] {
        move_hash(HOIST_DOMAIN, &self.host, &self.field)
    }
}

/// Move one root field into the existing object at root field `host`.
///
/// The inverse moves it back out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlungeLens {
    host: String,
    field: String,
}

impl PlungeLens {
    /// # Errors
    /// Refuses invalid names and a field named like its host.
    pub fn new(host: &str, field: &str) -> Result<Self, FieldLensError> {
        check_move(host, field)?;
        Ok(Self {
            host: host.to_owned(),
            field: field.to_owned(),
        })
    }

    /// The root field holding the nested object.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The field that moves.
    #[must_use]
    pub fn field(&self) -> &str {
        &self.field
    }

    /// Ordered content identity, domain-separated from [`HoistLens`].
    #[must_use]
    pub fn lens_hash(&self) -> [u8; 32] {
        move_hash(PLUNGE_DOMAIN, &self.host, &self.field)
    }
}

/// Run a whole plan inside the object at one root field.
///
/// Every step of the nested plan sees that object as its root, so any
/// lens reaches any depth; the nesting is bounded by [`MAX_PLAN_DEPTH`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InLens {
    field: String,
    plan: SchemaPlan,
}

impl InLens {
    /// # Errors
    /// Refuses an invalid name and a plan that would nest deeper than
    /// [`MAX_PLAN_DEPTH`].
    pub fn new(field: &str, plan: SchemaPlan) -> Result<Self, FieldLensError> {
        if !valid_field(field) || plan.depth() >= MAX_PLAN_DEPTH {
            return Err(FieldLensError::InvalidDeclaration);
        }
        Ok(Self {
            field: field.to_owned(),
            plan,
        })
    }

    /// The root field holding the nested object.
    #[must_use]
    pub fn field(&self) -> &str {
        &self.field
    }

    /// The nested plan.
    #[must_use]
    pub const fn plan(&self) -> &SchemaPlan {
        &self.plan
    }

    /// Content identity of the field and the nested plan's hash.
    #[must_use]
    pub fn lens_hash(&self) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new();
        hasher.update(IN_DOMAIN);
        hash_name(&mut hasher, &self.field);
        hasher.update(&self.plan.plan_hash());
        *hasher.finalize().as_bytes()
    }
}

const MAP_DOMAIN: &[u8] = b"id.schema-lens.map.v1\0";
const HEAD_DOMAIN: &[u8] = b"id.schema-lens.head.v1\0";

/// Run a whole plan inside every object of the array at one root field.
///
/// Each element is projected on its own, so element order and count are
/// kept exactly; an element that is not an object, or that the nested
/// plan refuses, is named by its index. Nesting counts toward
/// [`MAX_PLAN_DEPTH`] as an `in` step does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapLens {
    field: String,
    plan: SchemaPlan,
}

impl MapLens {
    /// # Errors
    /// Refuses an invalid name and a plan that would nest deeper than
    /// [`MAX_PLAN_DEPTH`].
    pub fn new(field: &str, plan: SchemaPlan) -> Result<Self, FieldLensError> {
        if !valid_field(field) || plan.depth() >= MAX_PLAN_DEPTH {
            return Err(FieldLensError::InvalidDeclaration);
        }
        Ok(Self {
            field: field.to_owned(),
            plan,
        })
    }

    /// The root field holding the array.
    #[must_use]
    pub fn field(&self) -> &str {
        &self.field
    }

    /// The plan run on every element.
    #[must_use]
    pub const fn plan(&self) -> &SchemaPlan {
        &self.plan
    }

    /// Content identity of the field and the nested plan's hash,
    /// domain-separated from [`InLens`].
    #[must_use]
    pub fn lens_hash(&self) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new();
        hasher.update(MAP_DOMAIN);
        hash_name(&mut hasher, &self.field);
        hasher.update(&self.plan.plan_hash());
        *hasher.finalize().as_bytes()
    }
}

/// Replace a one-element array at a root field with its element.
///
/// The inverse wraps the value in a one-element array again, so the
/// round trip is exact. An array of any other length is refused rather
/// than cut down, because the inverse could not restore what was cut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadLens {
    field: String,
}

impl HeadLens {
    /// # Errors
    /// Refuses an invalid name.
    pub fn new(field: &str) -> Result<Self, FieldLensError> {
        if !valid_field(field) {
            return Err(FieldLensError::InvalidDeclaration);
        }
        Ok(Self {
            field: field.to_owned(),
        })
    }

    /// The root field holding the array.
    #[must_use]
    pub fn field(&self) -> &str {
        &self.field
    }

    /// Content identity of the field.
    #[must_use]
    pub fn lens_hash(&self) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new();
        hasher.update(HEAD_DOMAIN);
        hash_name(&mut hasher, &self.field);
        *hasher.finalize().as_bytes()
    }
}

fn check_move(host: &str, field: &str) -> Result<(), FieldLensError> {
    if host == field || !valid_field(host) || !valid_field(field) {
        return Err(FieldLensError::InvalidDeclaration);
    }
    Ok(())
}

fn move_hash(domain: &[u8], host: &str, field: &str) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(domain);
    hash_name(&mut hasher, host);
    hash_name(&mut hasher, field);
    *hasher.finalize().as_bytes()
}

fn host_object<'a>(
    fields: &'a mut serde_json::Map<String, Value>,
    host: &str,
) -> Result<&'a mut serde_json::Map<String, Value>, FieldLensError> {
    fields
        .get_mut(host)
        .ok_or(FieldLensError::MissingSource)?
        .as_object_mut()
        .ok_or(FieldLensError::NotAnObject)
}

fn hoist_field(
    fields: &mut serde_json::Map<String, Value>,
    host: &str,
    field: &str,
) -> Result<(), FieldLensError> {
    if fields.contains_key(field) {
        return Err(FieldLensError::DestinationExists);
    }
    let value = host_object(fields, host)?
        .remove(field)
        .ok_or(FieldLensError::MissingSource)?;
    fields.insert(field.to_owned(), value);
    Ok(())
}

fn plunge_field(
    fields: &mut serde_json::Map<String, Value>,
    host: &str,
    field: &str,
) -> Result<(), FieldLensError> {
    if !fields.contains_key(field) {
        return Err(FieldLensError::MissingSource);
    }
    if host_object(fields, host)?.contains_key(field) {
        return Err(FieldLensError::DestinationExists);
    }
    let value = fields.remove(field).ok_or(FieldLensError::MissingSource)?;
    host_object(fields, host)?.insert(field.to_owned(), value);
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn projections_round_trip_opaque_fields_and_keep_source_bytes() {
        let wire =
            br#"{ "title": [null, {"x":true}], "revision": 7, "unknown": {"title":"nested"} }"#;
        let original: Value = serde_json::from_slice(wire).unwrap();
        let lens = RenameLens::new("title", "heading").unwrap();
        let projected = lens.project(&original).unwrap();
        assert_eq!(
            projected,
            json!({"heading":[null, {"x":true}], "revision":7, "unknown":{"title":"nested"}})
        );
        assert_eq!(lens.reverse(&projected), Ok(original.clone()));
        assert_eq!(original, serde_json::from_slice::<Value>(wire).unwrap());
        assert!(original.get("heading").is_none());
    }

    #[test]
    fn projected_edit_reverses_without_discarding_unknown_fields() {
        let lens = RenameLens::new("名前", "title").unwrap();
        let original = json!({"名前":"Old text","local":{"unrelated":true}});
        let mut view = lens.project(&original).unwrap();
        view["title"] = json!("Edited text");
        assert_eq!(
            lens.reverse(&view),
            Ok(json!({"名前":"Edited text","local":{"unrelated":true}}))
        );
        assert_eq!(original["名前"], "Old text");
    }

    #[test]
    fn collisions_and_missing_sources_are_refused_on_both_sides() {
        let lens = RenameLens::new("old", "new").unwrap();
        let both = json!({"old":null, "new":null});
        assert_eq!(lens.project(&both), Err(RenameError::DestinationExists));
        assert_eq!(lens.reverse(&both), Err(RenameError::DestinationExists));
        assert_eq!(both, json!({"old":null, "new":null}));
        assert_eq!(
            lens.project(&json!({"other":1})),
            Err(RenameError::MissingSource)
        );
        assert_eq!(
            lens.reverse(&json!({"old":1})),
            Err(RenameError::MissingSource)
        );
        assert_eq!(lens.project(&json!([])), Err(RenameError::NotAnObject));
    }

    #[test]
    fn hash_is_stable_and_distinguishes_order_and_field_framing() {
        let hash = RenameLens::new("a", "bc").unwrap().lens_hash();
        assert_eq!(hash, RenameLens::new("a", "bc").unwrap().lens_hash());
        assert_ne!(hash, RenameLens::new("bc", "a").unwrap().lens_hash());
        assert_ne!(hash, RenameLens::new("ab", "c").unwrap().lens_hash());
    }

    #[test]
    fn field_length_is_a_utf8_byte_budget() {
        assert!(RenameLens::new(&"é".repeat(64), "x").is_ok());
        assert_eq!(
            RenameLens::new(&"é".repeat(65), "x"),
            Err(RenameError::InvalidField)
        );
        assert_eq!(RenameLens::new("", "x"), Err(RenameError::InvalidField));
        assert_eq!(
            RenameLens::new("line\nbreak", "x"),
            Err(RenameError::InvalidField)
        );
        assert_eq!(RenameLens::new("x", "x"), Err(RenameError::IdenticalFields));
    }

    fn sample_chain() -> RenameChain {
        RenameChain::new(vec![
            RenameLens::new("a", "b").unwrap(),
            RenameLens::new("b", "c").unwrap(),
        ])
        .unwrap()
    }

    #[test]
    fn chain_reverses_in_opposite_order_and_keeps_edited_values() {
        let chain = sample_chain();
        let original = json!({"a":1, "unknown":{"a":2}});
        let mut projected = chain.project(&original).unwrap();
        assert_eq!(projected, json!({"c":1, "unknown":{"a":2}}));
        assert_eq!(chain.reverse(&projected), Ok(original.clone()));
        projected["c"] = json!(3);
        assert_eq!(
            chain.reverse(&projected),
            Ok(json!({"a":3, "unknown":{"a":2}}))
        );
        assert_eq!(original["a"], 1);
    }

    #[test]
    fn chain_refusals_identify_the_declared_step_without_mutating_input() {
        let chain = sample_chain();
        let original = json!({"a":1, "c":2});
        assert_eq!(
            chain.project(&original),
            Err(RenameChainError::Step {
                index: 1,
                reason: RenameError::DestinationExists,
            })
        );
        assert_eq!(
            chain.reverse(&original),
            Err(RenameChainError::Step {
                index: 0,
                reason: RenameError::DestinationExists,
            })
        );
        assert_eq!(
            chain.project(&json!([])),
            Err(RenameChainError::NotAnObject)
        );
        assert_eq!(original, json!({"a":1, "c":2}));
    }

    #[test]
    fn chain_identity_commits_to_step_order_and_has_its_own_domain() {
        let a = RenameLens::new("a", "b").unwrap();
        let b = RenameLens::new("b", "c").unwrap();
        let chain = sample_chain();
        assert_eq!(chain.chain_hash(), sample_chain().chain_hash());
        assert_ne!(
            chain.chain_hash(),
            RenameChain::new(vec![b, a.clone()]).unwrap().chain_hash()
        );
        assert_ne!(
            a.lens_hash(),
            RenameChain::new(vec![a]).unwrap().chain_hash()
        );
    }

    #[test]
    fn chain_length_is_bounded() {
        let lens = RenameLens::new("a", "b").unwrap();
        assert_eq!(
            RenameChain::new(Vec::new()),
            Err(RenameChainError::InvalidLength)
        );
        assert!(RenameChain::new(vec![lens.clone(); 32]).is_ok());
        assert_eq!(
            RenameChain::new(vec![lens; 33]),
            Err(RenameChainError::InvalidLength)
        );
    }

    #[test]
    fn wrap_round_trips_nested_edits_and_keeps_other_fields() {
        let lens = WrapLens::new("body", "note").unwrap();
        let source = json!({"body":{"tags":[1, 2]}, "unknown":null});
        let mut view = lens.project(&source).unwrap();
        assert_eq!(
            view,
            json!({"note":{"body":{"tags":[1, 2]}}, "unknown":null})
        );
        assert_eq!(lens.reverse(&view), Ok(source.clone()));
        view["note"]["body"]["tags"] = json!([3]);
        assert_eq!(
            lens.reverse(&view),
            Ok(json!({"body":{"tags":[3]}, "unknown":null}))
        );
        assert_eq!(source["body"]["tags"], json!([1, 2]));
    }

    #[test]
    fn wrap_refuses_collisions_and_nonreversible_wrapper_edits() {
        let lens = WrapLens::new("body", "note").unwrap();
        assert_eq!(
            lens.project(&json!({"body":1,"note":2})),
            Err(WrapError::DestinationExists)
        );
        assert_eq!(
            lens.reverse(&json!({"body":1,"note":{"body":2}})),
            Err(WrapError::DestinationExists)
        );
        assert_eq!(
            lens.reverse(&json!({"note":{"body":1,"extra":2}})),
            Err(WrapError::InvalidWrapper)
        );
        assert_eq!(
            lens.reverse(&json!({"note":{"different":1}})),
            Err(WrapError::InvalidWrapper)
        );
        assert_eq!(
            lens.reverse(&json!({"note":null})),
            Err(WrapError::InvalidWrapper)
        );
        assert_eq!(lens.reverse(&json!({})), Err(WrapError::MissingSource));
    }

    #[test]
    fn wrap_identity_is_ordered_and_distinct_from_rename() {
        let lens = WrapLens::new("body", "note").unwrap();
        assert_eq!(
            lens.lens_hash(),
            WrapLens::new("body", "note").unwrap().lens_hash()
        );
        assert_ne!(
            lens.lens_hash(),
            WrapLens::new("note", "body").unwrap().lens_hash()
        );
        assert_ne!(
            lens.lens_hash(),
            RenameLens::new("body", "note").unwrap().lens_hash()
        );
        assert_eq!(WrapLens::new("x", "x"), Err(WrapError::InvalidDeclaration));
        assert_eq!(
            WrapLens::new("x\n", "y"),
            Err(WrapError::InvalidDeclaration)
        );
    }

    fn mixed_plan() -> SchemaPlan {
        SchemaPlan::new(vec![
            SchemaStep::Rename(RenameLens::new("message", "body").unwrap()),
            SchemaStep::Wrap(WrapLens::new("body", "note").unwrap()),
            SchemaStep::Rename(RenameLens::new("note", "card").unwrap()),
        ])
        .unwrap()
    }

    #[test]
    fn mixed_plan_round_trips_edited_values_and_unknown_fields() {
        let plan = mixed_plan();
        let original = json!({"message":{"text":"old"},"metadata":[1]});
        let mut view = plan.project(&original).unwrap();
        assert_eq!(view, json!({"card":{"body":{"text":"old"}},"metadata":[1]}));
        assert_eq!(plan.reverse(&view), Ok(original.clone()));
        view["card"]["body"]["text"] = json!("new");
        assert_eq!(
            plan.reverse(&view),
            Ok(json!({"message":{"text":"new"},"metadata":[1]}))
        );
        assert_eq!(original["message"]["text"], "old");
    }

    #[test]
    fn mixed_plan_failure_names_original_step_and_leaves_the_input() {
        let plan = mixed_plan();
        let view = json!({"card":{"body":1,"extra":2}});
        assert_eq!(
            plan.reverse(&view),
            Err(SchemaPlanError::Step {
                index: 1,
                reason: SchemaStepError::Wrap(WrapError::InvalidWrapper),
            })
        );
        assert_eq!(view, json!({"card":{"body":1,"extra":2}}));
        let source = json!({"message":1,"card":2});
        assert_eq!(
            plan.project(&source),
            Err(SchemaPlanError::Step {
                index: 2,
                reason: SchemaStepError::Rename(RenameError::DestinationExists),
            })
        );
        assert_eq!(source, json!({"message":1,"card":2}));
    }

    #[test]
    fn mixed_plan_identity_commits_to_kind_and_order() {
        let rename = SchemaStep::Rename(RenameLens::new("body", "note").unwrap());
        let wrap = SchemaStep::Wrap(WrapLens::new("body", "note").unwrap());
        let ordered = SchemaPlan::new(vec![rename.clone(), wrap.clone()]).unwrap();
        assert_ne!(
            ordered.plan_hash(),
            SchemaPlan::new(vec![wrap.clone(), rename.clone()])
                .unwrap()
                .plan_hash()
        );
        assert_ne!(
            ordered.plan_hash(),
            SchemaPlan::new(vec![rename.clone(), rename])
                .unwrap()
                .plan_hash()
        );
        assert_eq!(SchemaPlan::new(vec![]), Err(SchemaPlanError::InvalidLength));
        assert_eq!(
            SchemaPlan::new(vec![wrap; 33]),
            Err(SchemaPlanError::InvalidLength)
        );
    }

    #[test]
    fn portable_plan_round_trip_keeps_ordered_identity_and_projection() {
        let plan = mixed_plan();
        let bytes = plan.to_json().unwrap();
        let read = SchemaPlan::from_json(&bytes).unwrap();
        assert_eq!(read, plan);
        assert_eq!(read.plan_hash(), plan.plan_hash());
        assert_eq!(read.to_json(), Ok(bytes));
        assert_eq!(
            read.project(&json!({"message":1})),
            Ok(json!({"card":{"body":1}}))
        );
    }

    #[test]
    fn portable_plan_refuses_unsupported_formats_and_unknown_fields() {
        assert_eq!(
            SchemaPlan::from_json(br#"{"format":"id.schema-lens.plan.v2","steps":[]}"#),
            Err(PlanWireError::UnsupportedFormat)
        );
        assert_eq!(
            SchemaPlan::from_json(br#"{"format":"id.schema-lens.plan.v1","steps":[{"op":"rename","from":"a","to":"b","extra":false}]}"#),
            Err(PlanWireError::InvalidJson)
        );
        assert_eq!(
            SchemaPlan::from_json(br#"{"format":"id.schema-lens.plan.v1","steps":[{"op":"rename","from":"a","from":"x","to":"b"}]}"#),
            Err(PlanWireError::InvalidJson)
        );
    }

    #[test]
    fn portable_plan_limits_bytes_and_reports_invalid_step_index() {
        assert_eq!(
            SchemaPlan::from_json(&vec![b' '; MAX_PLAN_WIRE_BYTES + 1]),
            Err(PlanWireError::TooLarge)
        );
        assert_eq!(
            SchemaPlan::from_json(br#"{"format":"id.schema-lens.plan.v1","steps":[]}"#),
            Err(PlanWireError::InvalidLength)
        );
        assert_eq!(
            SchemaPlan::from_json(br#"{"format":"id.schema-lens.plan.v1","steps":[{"op":"wrap","field":"a","wrapper":"box"},{"op":"rename","from":"x","to":"x"}]}"#),
            Err(PlanWireError::InvalidStep { index: 1, reason: SchemaStepError::Rename(RenameError::IdenticalFields) })
        );
    }

    #[test]
    fn lens_chain_and_plan_accessors_expose_declared_structure() {
        let rename = RenameLens::new("title", "heading").unwrap();
        assert_eq!(rename.old_field(), "title");
        assert_eq!(rename.new_field(), "heading");

        let wrap = WrapLens::new("heading", "meta").unwrap();
        assert_eq!(wrap.field(), "heading");
        assert_eq!(wrap.wrapper(), "meta");

        let chain = RenameChain::new(vec![rename.clone()]).unwrap();
        assert_eq!(chain.len(), 1);
        assert!(!chain.is_empty());
        assert_eq!(chain.steps(), &[rename.clone()]);

        let s1 = SchemaStep::Rename(rename.clone());
        let s2 = SchemaStep::Wrap(wrap.clone());
        assert!(s1.is_rename() && !s1.is_wrap());
        assert!(s2.is_wrap() && !s2.is_rename());
        assert_eq!(s1.lens_hash(), rename.lens_hash());
        assert_eq!(s2.lens_hash(), wrap.lens_hash());

        let plan = SchemaPlan::new(vec![s1, s2]).unwrap();
        assert_eq!(plan.len(), 2);
        assert!(!plan.is_empty());
        assert_eq!(plan.steps().len(), 2);
    }

    #[test]
    fn add_projects_a_default_and_reverses_exactly() {
        let lens = AddLens::new("tags", json!([])).unwrap();
        let original = json!({"title":"t","other":{"tags":1}});
        let view = lens.project(&original).unwrap();
        assert_eq!(view, json!({"title":"t","other":{"tags":1},"tags":[]}));
        assert_eq!(lens.reverse(&view), Ok(original.clone()));
        assert_eq!(lens.project(&view), Err(FieldLensError::DestinationExists));
        assert_eq!(lens.reverse(&original), Err(FieldLensError::MissingSource));
        assert_eq!(lens.project(&json!(1)), Err(FieldLensError::NotAnObject));
        assert_eq!(lens.field(), "tags");
        assert_eq!(lens.default_value(), &json!([]));
    }

    #[test]
    fn remove_drops_a_field_and_restores_its_default() {
        let lens = RemoveLens::new("legacy", json!(false)).unwrap();
        let original = json!({"legacy":true,"keep":1});
        let view = lens.project(&original).unwrap();
        assert_eq!(view, json!({"keep":1}));
        assert_eq!(lens.reverse(&view), Ok(json!({"legacy":false,"keep":1})));
        assert_eq!(lens.project(&view), Err(FieldLensError::MissingSource));
        assert_eq!(
            lens.reverse(&original),
            Err(FieldLensError::DestinationExists)
        );
    }

    #[test]
    fn defaults_are_bounded() {
        let big = Value::String("x".repeat(MAX_DEFAULT_BYTES));
        assert_eq!(
            AddLens::new("a", big),
            Err(FieldLensError::InvalidDeclaration)
        );
        assert_eq!(
            RemoveLens::new("", json!(null)),
            Err(FieldLensError::InvalidDeclaration)
        );
        assert!(AddLens::new("a", json!({"nested":[1,2,{"k":null}]})).is_ok());
    }

    #[test]
    fn convert_maps_through_a_bijective_table_both_ways() {
        let lens = ConvertLens::new(
            "state",
            vec![(json!("todo"), json!(0)), (json!("done"), json!(1))],
        )
        .unwrap();
        let original = json!({"state":"done","n":2});
        let mut view = lens.project(&original).unwrap();
        assert_eq!(view, json!({"state":1,"n":2}));
        assert_eq!(lens.reverse(&view), Ok(original));
        view["state"] = json!(0);
        assert_eq!(lens.reverse(&view), Ok(json!({"state":"todo","n":2})));
        assert_eq!(
            lens.project(&json!({"state":"lost"})),
            Err(FieldLensError::Unmapped)
        );
        assert_eq!(
            lens.reverse(&json!({"state":1.0})),
            Err(FieldLensError::Unmapped)
        );
        assert_eq!(lens.project(&json!({})), Err(FieldLensError::MissingSource));
        assert_eq!(lens.pairs().len(), 2);
    }

    #[test]
    fn convert_refuses_tables_that_are_not_one_to_one_scalars() {
        let refused = |pairs: Vec<(Value, Value)>| ConvertLens::new("f", pairs);
        assert_eq!(refused(vec![]), Err(FieldLensError::InvalidDeclaration));
        assert_eq!(
            refused(vec![(json!(1), json!("a")), (json!(1), json!("b"))]),
            Err(FieldLensError::InvalidDeclaration)
        );
        assert_eq!(
            refused(vec![(json!(1), json!("a")), (json!(2), json!("a"))]),
            Err(FieldLensError::InvalidDeclaration)
        );
        assert_eq!(
            refused(vec![(json!([1]), json!("a"))]),
            Err(FieldLensError::InvalidDeclaration)
        );
        assert_eq!(
            refused((0..65).map(|n| (json!(n), json!(n + 100))).collect()),
            Err(FieldLensError::InvalidDeclaration)
        );
    }

    #[test]
    fn value_lens_hashes_ignore_key_order_and_separate_kinds() {
        let one: Value = serde_json::from_str(r#"{"a":1,"b":[true,null]}"#).unwrap();
        let two: Value = serde_json::from_str(r#"{"b":[true,null],"a":1}"#).unwrap();
        let add = AddLens::new("x", one.clone()).unwrap().lens_hash();
        assert_eq!(add, AddLens::new("x", two).unwrap().lens_hash());
        assert_ne!(add, RemoveLens::new("x", one).unwrap().lens_hash());
        assert_ne!(add, AddLens::new("x", json!({"a":1})).unwrap().lens_hash());
        assert_ne!(
            AddLens::new("x", json!("1")).unwrap().lens_hash(),
            AddLens::new("x", json!(1)).unwrap().lens_hash()
        );
        let convert = ConvertLens::new("x", vec![(json!(1), json!(2))]).unwrap();
        let flipped = ConvertLens::new("x", vec![(json!(2), json!(1))]).unwrap();
        assert_ne!(convert.lens_hash(), flipped.lens_hash());
    }

    #[test]
    fn a_plan_with_every_operation_round_trips_on_the_wire_and_in_data() {
        let wire = br#"{"format":"id.schema-lens.plan.v1","steps":[
            {"op":"rename","from":"name","to":"title"},
            {"op":"add","field":"tags","default":{"b":1,"a":[]}},
            {"op":"remove","field":"legacy","default":0},
            {"op":"convert","field":"state","pairs":[["todo",0],["done",1]]},
            {"op":"wrap","field":"title","wrapper":"meta"}
        ]}"#;
        let plan = SchemaPlan::from_json(wire).unwrap();
        let original = json!({"name":"n","legacy":0,"state":"todo","keep":true});
        let view = plan.project(&original).unwrap();
        assert_eq!(
            view,
            json!({"meta":{"title":"n"},"tags":{"a":[],"b":1},"state":0,"keep":true})
        );
        assert_eq!(plan.reverse(&view), Ok(original));
        let bytes = plan.to_json().unwrap();
        let read = SchemaPlan::from_json(&bytes).unwrap();
        assert_eq!(read, plan);
        assert_eq!(read.plan_hash(), plan.plan_hash());
        assert_eq!(
            plan.project(&json!({"name":"n","legacy":0,"state":"other"})),
            Err(SchemaPlanError::Step {
                index: 3,
                reason: SchemaStepError::Field(FieldLensError::Unmapped),
            })
        );
        assert_eq!(
            SchemaPlan::from_json(br#"{"format":"id.schema-lens.plan.v1","steps":[{"op":"convert","field":"s","pairs":[[1,{"x":1}]]}]}"#),
            Err(PlanWireError::InvalidStep {
                index: 0,
                reason: SchemaStepError::Field(FieldLensError::InvalidDeclaration),
            })
        );
    }

    #[test]
    fn hoist_and_plunge_move_fields_across_one_level_exactly() {
        let hoist = SchemaPlan::new(vec![SchemaStep::Hoist(
            HoistLens::new("meta", "title").unwrap(),
        )])
        .unwrap();
        let original = json!({"meta":{"title":"t"},"body":1});
        let view = hoist.project(&original).unwrap();
        assert_eq!(view, json!({"meta":{},"title":"t","body":1}));
        assert_eq!(hoist.reverse(&view), Ok(original.clone()));
        let plunge = SchemaPlan::new(vec![SchemaStep::Plunge(
            PlungeLens::new("meta", "title").unwrap(),
        )])
        .unwrap();
        assert_eq!(plunge.project(&view), Ok(original));
        assert_eq!(
            hoist.project(&json!({"meta":{"title":1},"title":2})),
            Err(SchemaPlanError::Step {
                index: 0,
                reason: SchemaStepError::Field(FieldLensError::DestinationExists),
            })
        );
        assert_eq!(
            hoist.project(&json!({"meta":[1]})),
            Err(SchemaPlanError::Step {
                index: 0,
                reason: SchemaStepError::Field(FieldLensError::NotAnObject),
            })
        );
        assert_eq!(
            plunge.project(&json!({"meta":{"title":1},"title":2})),
            Err(SchemaPlanError::Step {
                index: 0,
                reason: SchemaStepError::Field(FieldLensError::DestinationExists),
            })
        );
        assert_eq!(
            HoistLens::new("a", "a"),
            Err(FieldLensError::InvalidDeclaration)
        );
        assert_ne!(
            HoistLens::new("a", "b").unwrap().lens_hash(),
            PlungeLens::new("a", "b").unwrap().lens_hash()
        );
    }

    #[test]
    fn an_in_step_runs_a_nested_plan_at_any_depth() {
        let inner = SchemaPlan::new(vec![
            SchemaStep::Rename(RenameLens::new("first", "given").unwrap()),
            SchemaStep::Convert(
                ConvertLens::new("kind", vec![(json!("p"), json!("person"))]).unwrap(),
            ),
        ])
        .unwrap();
        let deeper =
            SchemaPlan::new(vec![SchemaStep::In(InLens::new("name", inner).unwrap())]).unwrap();
        let plan =
            SchemaPlan::new(vec![SchemaStep::In(InLens::new("author", deeper).unwrap())]).unwrap();
        assert_eq!(plan.depth(), 3);
        let original = json!({"author":{"name":{"first":"Ada","kind":"p"},"id":7},"n":1});
        let view = plan.project(&original).unwrap();
        assert_eq!(
            view,
            json!({"author":{"name":{"given":"Ada","kind":"person"},"id":7},"n":1})
        );
        assert_eq!(plan.reverse(&view), Ok(original));
        assert_eq!(
            plan.project(&json!({"author":{"name":{"first":"A","kind":"q"}}})),
            Err(SchemaPlanError::Step {
                index: 0,
                reason: SchemaStepError::In(Box::new(SchemaPlanError::Step {
                    index: 0,
                    reason: SchemaStepError::In(Box::new(SchemaPlanError::Step {
                        index: 1,
                        reason: SchemaStepError::Field(FieldLensError::Unmapped),
                    })),
                })),
            })
        );
        assert_eq!(
            plan.project(&json!({"author":3})),
            Err(SchemaPlanError::Step {
                index: 0,
                reason: SchemaStepError::Field(FieldLensError::NotAnObject),
            })
        );
        let wire = plan.to_json().unwrap();
        let read = SchemaPlan::from_json(&wire).unwrap();
        assert_eq!(read, plan);
        assert_eq!(read.plan_hash(), plan.plan_hash());
    }

    #[test]
    fn nesting_is_bounded_and_nested_wire_errors_name_their_path() {
        let leaf = || {
            SchemaPlan::new(vec![SchemaStep::Rename(RenameLens::new("a", "b").unwrap())]).unwrap()
        };
        let wrap =
            |plan| SchemaPlan::new(vec![SchemaStep::In(InLens::new("x", plan).unwrap())]).unwrap();
        let three = wrap(wrap(leaf()));
        assert_eq!(three.depth(), MAX_PLAN_DEPTH - 1);
        assert!(InLens::new("x", three.clone()).is_ok());
        assert_eq!(
            InLens::new("x", wrap(three)),
            Err(FieldLensError::InvalidDeclaration)
        );
        assert_eq!(
            SchemaPlan::from_json(br#"{"format":"id.schema-lens.plan.v1","steps":[{"op":"in","field":"x","steps":[{"op":"hoist","host":"h","field":"h"}]}]}"#),
            Err(PlanWireError::InvalidStep {
                index: 0,
                reason: SchemaStepError::In(Box::new(SchemaPlanError::Step {
                    index: 0,
                    reason: SchemaStepError::Field(FieldLensError::InvalidDeclaration),
                })),
            })
        );
        assert_eq!(
            SchemaPlan::from_json(br#"{"format":"id.schema-lens.plan.v1","steps":[{"op":"in","field":"x","steps":[]}]}"#),
            Err(PlanWireError::InvalidStep {
                index: 0,
                reason: SchemaStepError::In(Box::new(SchemaPlanError::InvalidLength)),
            })
        );
    }

    #[test]
    fn map_runs_a_plan_on_every_array_element_and_names_a_refusal() {
        let element = SchemaPlan::new(vec![
            SchemaStep::Rename(RenameLens::new("n", "name").unwrap()),
            SchemaStep::Add(AddLens::new("tags", json!([])).unwrap()),
        ])
        .unwrap();
        let plan = SchemaPlan::new(vec![SchemaStep::Map(
            MapLens::new("items", element).unwrap(),
        )])
        .unwrap();
        assert_eq!(plan.depth(), 2);
        let original = json!({"items":[{"n":"a"},{"n":"b","x":1}],"total":2});
        let view = plan.project(&original).unwrap();
        assert_eq!(
            view,
            json!({"items":[{"name":"a","tags":[]},{"name":"b","x":1,"tags":[]}],"total":2})
        );
        assert_eq!(plan.reverse(&view), Ok(original));
        assert_eq!(plan.project(&json!({"items":[]})), Ok(json!({"items":[]})));
        assert_eq!(
            plan.project(&json!({"items":[{"n":1},{"m":2}]})),
            Err(SchemaPlanError::Step {
                index: 0,
                reason: SchemaStepError::Map {
                    element: 1,
                    error: Box::new(SchemaPlanError::Step {
                        index: 0,
                        reason: SchemaStepError::Rename(RenameError::MissingSource),
                    }),
                },
            })
        );
        assert_eq!(
            plan.project(&json!({"items":[{"n":1},3]})),
            Err(SchemaPlanError::Step {
                index: 0,
                reason: SchemaStepError::Map {
                    element: 1,
                    error: Box::new(SchemaPlanError::NotAnObject),
                },
            })
        );
        assert_eq!(
            plan.project(&json!({"items":{"n":1}})),
            Err(SchemaPlanError::Step {
                index: 0,
                reason: SchemaStepError::Field(FieldLensError::WrongShape),
            })
        );
    }

    #[test]
    fn head_unwraps_only_a_one_element_array_and_rewraps_it() {
        let plan =
            SchemaPlan::new(vec![SchemaStep::Head(HeadLens::new("owner").unwrap())]).unwrap();
        let original = json!({"owner":[{"id":1}]});
        let view = plan.project(&original).unwrap();
        assert_eq!(view, json!({"owner":{"id":1}}));
        assert_eq!(plan.reverse(&view), Ok(original));
        for refused in [
            json!({"owner":[]}),
            json!({"owner":[1,2]}),
            json!({"owner":1}),
        ] {
            assert_eq!(
                plan.project(&refused),
                Err(SchemaPlanError::Step {
                    index: 0,
                    reason: SchemaStepError::Field(FieldLensError::WrongShape),
                })
            );
        }
    }

    #[test]
    fn map_and_head_round_trip_on_the_wire_and_count_toward_depth() {
        let wire = br#"{"format":"id.schema-lens.plan.v1","steps":[
            {"op":"head","field":"owner"},
            {"op":"map","field":"items","steps":[{"op":"in","field":"meta","steps":[{"op":"rename","from":"a","to":"b"}]}]}
        ]}"#;
        let plan = SchemaPlan::from_json(wire).unwrap();
        assert_eq!(plan.depth(), 3);
        let read = SchemaPlan::from_json(&plan.to_json().unwrap()).unwrap();
        assert_eq!(read, plan);
        assert_eq!(read.plan_hash(), plan.plan_hash());
        let original = json!({"owner":["o"],"items":[{"meta":{"a":1}}]});
        let view = plan.project(&original).unwrap();
        assert_eq!(view, json!({"owner":"o","items":[{"meta":{"b":1}}]}));
        assert_eq!(plan.reverse(&view), Ok(original));
        let inner =
            || SchemaPlan::new(vec![SchemaStep::Head(HeadLens::new("x").unwrap())]).unwrap();
        let in_lens = SchemaStep::In(InLens::new("x", inner()).unwrap());
        let map_lens = SchemaStep::Map(MapLens::new("x", inner()).unwrap());
        assert_ne!(in_lens.lens_hash(), map_lens.lens_hash());
    }
}
