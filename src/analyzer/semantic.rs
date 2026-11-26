use crate::ast::NodeIndex;

/// What the analyzer learned about a tree: the symbol each declaration creates and the type of
/// each symbol. Every table is indexed by a `u32` id.
#[derive(Debug)]
pub struct Semantic {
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
}

impl Semantic {
    pub(crate) fn new(node_count: u32) -> Semantic {
        Semantic {
            symbols: Vec::new(),
            symbol_types: Vec::new(),
            symbol_usages: Vec::new(),
            node_symbols: vec![SymbolId::NULL; node_count as usize],
            node_types: vec![Type::Unresolved; node_count as usize],
        }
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
    /// The node that declares the symbol: a `VariableDeclaration`, a `FormalParameter` or a
    /// `FunctionDeclaration`, as given by `kind`.
    pub declaration: NodeIndex,
    pub kind: SymbolKind,
    /// Whether the symbol can be assigned to, which only a `let mut` variable can.
    pub mutable: bool,
    /// Whether the symbol shadows a symbol of the same name in an enclosing scope, which the
    /// binder computes when it declares the symbol.
    pub shadows: bool,
}

/// Where a [`Symbol`] is used in code that can run, which codegen needs because Swift warns
/// about a local that is never read, or a `var` that is never assigned. Statements after a
/// `return` cannot run, and codegen drops them, so their uses are not counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SymbolUsage {
    /// Whether any expression reads the symbol. A compound assignment such as `a += 1` reads
    /// its target, but `a = 1` does not.
    pub read: bool,
    /// Whether any assignment assigns to the symbol.
    pub assigned: bool,
}

/// What a [`Symbol`] names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SymbolKind {
    Variable,
    Parameter,
    /// A function, whose symbol type is the type it returns, [`Type::Void`] when it returns
    /// no value. Its parameter types are read from its declaration.
    Function,
}

impl SymbolKind {
    /// The kind as named in diagnostics.
    pub const fn name(self) -> &'static str {
        match self {
            SymbolKind::Variable => "variable",
            SymbolKind::Parameter => "parameter",
            SymbolKind::Function => "function",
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
    /// The type of an expression that produces no value: a call to a function without a
    /// return type, or an assignment. It is only accepted as the expression of an
    /// `ExpressionStatement`.
    Void,
}

impl Type {
    /// The type as written in skank source, for diagnostics.
    pub const fn name(self) -> &'static str {
        match self {
            Type::Unresolved => "unresolved",
            Type::Error => "error",
            Type::Float64 => "Float64",
            Type::Bool => "Bool",
            Type::String => "String",
            Type::Void => "Void",
        }
    }
}
