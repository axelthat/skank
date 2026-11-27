use crate::ast::{Node, NodeIndex, Tree};

/// What the analyzer learned about a tree: the symbol each declaration creates, the type of
/// each symbol, and the members of each struct. Every table is indexed by a `u32` id.
#[derive(Debug)]
pub struct Semantic {
    /// Indexed by [`StructId`], in declaration order.
    structs: Vec<Struct>,
    /// Indexed by [`SymbolId`], in declaration order.
    symbols: Vec<Symbol>,
    /// Indexed by [`SymbolId`]. Filled by the checker.
    symbol_types: Vec<Type>,
    /// Indexed by [`SymbolId`]. Filled by the binder.
    symbol_usages: Vec<SymbolUsage>,
    /// Indexed by [`NodeIndex`]. The symbol a binding declares or an identifier reference
    /// refers to, [`SymbolId::NULL`] for every other node and for an unresolved reference.
    node_symbols: Vec<SymbolId>,
    /// Indexed by [`NodeIndex`]. Filled by the checker. The type of every expression,
    /// [`Type::Unresolved`] for every other node.
    node_types: Vec<Type>,
    /// Indexed by [`NodeIndex`]. Filled by the checker. The member a `MemberExpression` names,
    /// [`Member::None`] for every other node and for a name that is no member.
    node_members: Vec<Member>,
}

impl Semantic {
    pub(crate) fn new(node_count: u32) -> Semantic {
        Semantic {
            structs: Vec::new(),
            symbols: Vec::new(),
            symbol_types: Vec::new(),
            symbol_usages: Vec::new(),
            node_symbols: vec![SymbolId::NULL; node_count as usize],
            node_types: vec![Type::Unresolved; node_count as usize],
            node_members: vec![Member::None; node_count as usize],
        }
    }

    /// The struct with the given id.
    pub fn struct_info(&self, id: StructId) -> &Struct {
        &self.structs[id.0 as usize]
    }

    /// The member the `MemberExpression` at `node` names, or [`Member::None`] when `node` is
    /// not one.
    pub fn node_member(&self, node: NodeIndex) -> Member {
        self.node_members[node.as_u32() as usize]
    }

    /// The symbol with the given id.
    pub fn symbol(&self, id: SymbolId) -> Symbol {
        self.symbols[id.0 as usize]
    }

    /// The type of the symbol with the given id.
    pub fn symbol_type(&self, id: SymbolId) -> Type {
        self.symbol_types[id.0 as usize]
    }

    /// How the symbol with the given id is used.
    pub fn symbol_usage(&self, id: SymbolId) -> SymbolUsage {
        self.symbol_usages[id.0 as usize]
    }

    /// The symbol declared by a binding or referred to by an identifier reference at `node`,
    /// or [`SymbolId::NULL`] when there is none.
    pub fn node_symbol(&self, node: NodeIndex) -> SymbolId {
        self.node_symbols[node.as_u32() as usize]
    }

    /// The type of the expression at `node`, such as [`Type::Float64`] for `a + 1`. It is
    /// [`Type::Unresolved`] when `node` is not an expression.
    pub fn node_type(&self, node: NodeIndex) -> Type {
        self.node_types[node.as_u32() as usize]
    }

    /// The number of symbols, which bounds every [`SymbolId`].
    pub fn symbol_count(&self) -> u32 {
        self.symbols.len() as u32
    }

    /// Adds a struct declared by the `StructDeclaration` at `declaration`, without members.
    pub(crate) fn add_struct(&mut self, declaration: NodeIndex) -> StructId {
        let id = u32::try_from(self.structs.len()).expect("struct count fits in u32");
        self.structs.push(Struct {
            declaration,
            implementation: NodeIndex::NULL,
            fields: Vec::new(),
            methods: Vec::new(),
        });
        StructId(id)
    }

    /// The number of structs, which bounds every [`StructId`].
    pub fn struct_count(&self) -> u32 {
        self.structs.len() as u32
    }

    /// The id of every struct, in declaration order.
    pub fn struct_ids(&self) -> impl Iterator<Item = StructId> + use<> {
        (0..self.struct_count()).map(StructId)
    }

    pub(crate) fn struct_info_mut(&mut self, id: StructId) -> &mut Struct {
        &mut self.structs[id.0 as usize]
    }

    pub(crate) fn set_node_member(&mut self, node: NodeIndex, member: Member) {
        debug_assert_eq!(self.node_members[node.as_u32() as usize], Member::None);
        self.node_members[node.as_u32() as usize] = member;
    }

    /// Adds `symbol`, declared by the `binding` node, with its type still unresolved.
    pub(crate) fn add_symbol(&mut self, symbol: Symbol, binding: NodeIndex) -> SymbolId {
        let id = u32::try_from(self.symbols.len()).expect("symbol count fits in u32");
        assert!(id != SymbolId::NULL.0, "symbol count reaches the NULL id");
        self.symbols.push(symbol);
        self.symbol_types.push(Type::Unresolved);
        self.symbol_usages.push(SymbolUsage::default());
        self.node_symbols[binding.as_u32() as usize] = SymbolId(id);
        SymbolId(id)
    }

    /// Records that the identifier reference at `reference` refers to `symbol`.
    pub(crate) fn set_node_symbol(&mut self, reference: NodeIndex, symbol: SymbolId) {
        debug_assert!(self.node_symbols[reference.as_u32() as usize].is_null());
        self.node_symbols[reference.as_u32() as usize] = symbol;
    }

    /// Records that the symbol with the given id is read somewhere.
    pub(crate) fn mark_read(&mut self, id: SymbolId) {
        self.symbol_usages[id.0 as usize].read = true;
    }

    /// Records that the symbol with the given id is assigned to somewhere.
    pub(crate) fn mark_assigned(&mut self, id: SymbolId) {
        self.symbol_usages[id.0 as usize].assigned = true;
    }

    pub(crate) fn set_node_type(&mut self, node: NodeIndex, node_type: Type) {
        debug_assert_eq!(self.node_types[node.as_u32() as usize], Type::Unresolved);
        self.node_types[node.as_u32() as usize] = node_type;
    }

    pub(crate) fn set_symbol_type(&mut self, id: SymbolId, symbol_type: Type) {
        debug_assert_eq!(self.symbol_types[id.0 as usize], Type::Unresolved);
        self.symbol_types[id.0 as usize] = symbol_type;
    }
}

/// An index into the structs of a [`Semantic`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StructId(u32);

impl StructId {
    /// The raw id, for side tables that are indexed by struct.
    pub fn as_u32(self) -> u32 {
        self.0
    }
}

/// A declared struct and its members. Fields and methods share one namespace, because a
/// TypeScript class cannot have a property and a method of the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Struct {
    /// The `StructDeclaration`.
    pub declaration: NodeIndex,
    /// The `ImplDeclaration` of its methods, [`NodeIndex::NULL`] when it has none.
    pub implementation: NodeIndex,
    /// In declaration order. A field that redeclares a member is left out.
    pub fields: Vec<Field>,
    /// The `FunctionDeclaration` of every method, in declaration order. A method that
    /// redeclares a member is left out.
    pub methods: Vec<NodeIndex>,
}

impl Struct {
    /// The member called `name`, or [`Member::None`] when there is none.
    pub fn member(&self, tree: &Tree<'_>, name: &str) -> Member {
        if let Some(position) = self
            .fields
            .iter()
            .position(|field| tree.text(field.name) == name)
        {
            return Member::Field(position as u32);
        }
        self.methods
            .iter()
            .find(|&&method| tree.text(method_name(tree, method)) == name)
            .map_or(Member::None, |&method| Member::Method(method))
    }
}

/// The `IdentifierName` of the method declared by the `FunctionDeclaration` at `method`.
pub fn method_name(tree: &Tree<'_>, method: NodeIndex) -> NodeIndex {
    let Node::FunctionDeclaration(declaration) = *tree.node(method) else {
        unreachable!("not a method: {method:?}");
    };
    declaration.name
}

/// A field of a [`Struct`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field {
    /// The `IdentifierName` of its `FieldDeclaration`.
    pub name: NodeIndex,
    /// The type annotation of its `FieldDeclaration`.
    pub type_annotation: NodeIndex,
    /// Filled by the checker.
    pub field_type: Type,
}

/// What a `MemberExpression` names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Member {
    None,
    /// The field at this position in [`Struct::fields`].
    Field(u32),
    /// The method declared by this `FunctionDeclaration`.
    Method(NodeIndex),
}

/// An index into the symbols of a [`Semantic`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SymbolId(u32);

impl SymbolId {
    /// Stands in for an absent symbol. It never indexes a symbol.
    pub const NULL: SymbolId = SymbolId(u32::MAX);

    pub fn is_null(self) -> bool {
        self == SymbolId::NULL
    }

    /// The raw id, for side tables that are indexed by symbol.
    pub fn as_u32(self) -> u32 {
        self.0
    }
}

/// A declared name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Symbol {
    /// The node that declares the symbol: a `VariableDeclaration`, a `FormalParameter`, a
    /// `SelfParameter`, a `FunctionDeclaration` or a `StructDeclaration`, as given by `kind`.
    pub declaration: NodeIndex,
    pub kind: SymbolKind,
    /// Whether the symbol can be assigned to, which only a `let mut` variable can, or whose
    /// fields can be assigned to, which also `mut self` and `&mut self` can.
    pub mutable: bool,
}

/// Where a [`Symbol`] is used in code that can run, which codegen needs because Swift warns
/// about a local that is never read, or a `var` that is never assigned. Statements after a
/// `return` cannot run, and codegen drops them, so their uses are not counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SymbolUsage {
    /// Whether any expression reads the symbol. A compound assignment such as `a += 1` reads
    /// its target, but `a = 1` does not.
    pub read: bool,
    /// Whether any assignment assigns to the symbol or to one of its fields, or any call to a
    /// `&mut self` method changes it.
    pub assigned: bool,
}

/// What a [`Symbol`] names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SymbolKind {
    Variable,
    Parameter,
    /// The `self` of a method, whose symbol type is the struct of the method.
    SelfParameter,
    /// A function, whose symbol type is the type it returns, [`Type::Void`] when it returns
    /// no value. Its parameter types are read from its declaration.
    Function,
    /// A struct, whose symbol type is [`Type::Struct`], set by the binder.
    Struct,
}

impl SymbolKind {
    /// The kind as named in diagnostics.
    pub const fn name(self) -> &'static str {
        match self {
            SymbolKind::Variable => "variable",
            SymbolKind::Parameter | SymbolKind::SelfParameter => "parameter",
            SymbolKind::Function => "function",
            SymbolKind::Struct => "struct",
        }
    }
}

/// The type of a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    /// A symbol whose type the checker has not computed yet.
    Unresolved,
    /// The type of a value that an earlier error made meaningless, such as a reference to an
    /// undeclared name. It is assignable to and from every type, so one mistake is reported
    /// once instead of again at every use of the value.
    Error,
    Float64,
    Bool,
    String,
    /// A value of a struct.
    Struct(StructId),
    /// The type of an expression that produces no value: a call to a function without a
    /// return type, or an assignment. It is only accepted as the expression of an
    /// `ExpressionStatement`.
    Void,
}

impl Type {
    /// The type as written in skank source, for diagnostics. A struct is named by its
    /// declaration, so it has no name here.
    pub fn name(self) -> &'static str {
        match self {
            Type::Unresolved => "unresolved",
            Type::Error => "error",
            Type::Float64 => "Float64",
            Type::Bool => "Bool",
            Type::String => "String",
            Type::Void => "Void",
            Type::Struct(_) => unreachable!("a struct is named by its declaration"),
        }
    }
}
