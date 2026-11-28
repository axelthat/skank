use crate::token::{Span, TokenKind};

/// A parsed source file. Nodes refer to each other by [`NodeIndex`], and node text is read
/// from the source through each node's span.
#[derive(Debug)]
pub struct Tree<'source> {
    /// The source text the tree was parsed from.
    source: &'source str,
    /// The [`Program`] node. Set once parsing finishes.
    pub root: NodeIndex,
    /// Errors found while building the tree.
    pub diagnostics: Vec<Diagnostic>,
    // Nodes and spans are stored separately so that a pass reading only one of them
    // does not pull the other into cache.
    nodes: Vec<Node>,
    spans: Vec<Span>,
    /// Children of variadic nodes, addressed by [`IndexRange`].
    children: Vec<NodeIndex>,
}

impl<'source> Tree<'source> {
    pub(crate) fn new(source: &'source str) -> Tree<'source> {
        Tree {
            source,
            root: NodeIndex::NULL,
            diagnostics: Vec::new(),
            nodes: Vec::new(),
            spans: Vec::new(),
            children: Vec::new(),
        }
    }

    /// The number of nodes, which bounds every [`NodeIndex`] in the tree.
    pub fn node_count(&self) -> u32 {
        self.nodes.len() as u32
    }

    /// The node at `index`.
    pub fn node(&self, index: NodeIndex) -> &Node {
        &self.nodes[index.0 as usize]
    }

    /// The source span of the node at `index`.
    pub fn span(&self, index: NodeIndex) -> Span {
        self.spans[index.0 as usize]
    }

    /// The source text the tree was parsed from.
    pub fn source(&self) -> &'source str {
        self.source
    }

    /// The source text the node at `index` covers.
    pub fn text(&self, index: NodeIndex) -> &'source str {
        let span = self.span(index);
        &self.source[span.start as usize..span.end as usize]
    }

    /// The children addressed by `range`.
    pub fn children(&self, range: IndexRange) -> &[NodeIndex] {
        &self.children[range.start as usize..(range.start + range.len) as usize]
    }

    pub(crate) fn add_node(&mut self, node: Node, span: Span) -> NodeIndex {
        let index = u32::try_from(self.nodes.len()).expect("node count fits in u32");
        assert!(
            index != NodeIndex::NULL.0,
            "node count reaches the NULL index"
        );
        self.nodes.push(node);
        self.spans.push(span);
        NodeIndex(index)
    }

    pub(crate) fn add_children(&mut self, list: &[NodeIndex]) -> IndexRange {
        let start = u32::try_from(self.children.len()).expect("total child count fits in u32");
        let len = u32::try_from(list.len()).expect("child count fits in u32");
        self.children.extend_from_slice(list);
        IndexRange { start, len }
    }
}

/// An index into the nodes of a [`Tree`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeIndex(u32);

impl NodeIndex {
    /// Stands in for an absent optional child. It never indexes a node.
    pub const NULL: NodeIndex = NodeIndex(u32::MAX);

    pub fn is_null(self) -> bool {
        self == NodeIndex::NULL
    }

    /// The raw index, for side tables that are indexed by node.
    pub fn as_u32(self) -> u32 {
        self.0
    }
}

/// A run of child indices stored contiguously in a [`Tree`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndexRange {
    pub start: u32,
    pub len: u32,
}

/// An error found in the source, located by span.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub message: String,
    pub span: Span,
    /// A suggestion for how to fix the error.
    pub help: Option<&'static str>,
}

/// A node. Its source span is stored separately, see [`Tree::span`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Node {
    Program(Program),
    StructDeclaration(StructDeclaration),
    FieldDeclaration(FieldDeclaration),
    ImplDeclaration(ImplDeclaration),
    FunctionDeclaration(FunctionDeclaration),
    FormalParameters(FormalParameters),
    SelfParameter(SelfParameter),
    FormalParameter(FormalParameter),
    VariableDeclaration(VariableDeclaration),
    ReturnStatement(ReturnStatement),
    WhileStatement(WhileStatement),
    DoWhileStatement(DoWhileStatement),
    LabeledStatement(LabeledStatement),
    BreakStatement(BreakStatement),
    ContinueStatement(ContinueStatement),
    BlockStatement(BlockStatement),
    ExpressionStatement(ExpressionStatement),
    BindingIdentifier,
    /// A name read as a value, such as `a` in `let b = a + 1;`. The analyzer also accepts the
    /// name of a struct, as the object of a [`MemberExpression`] that calls a static method.
    IdentifierReference,
    /// A name that is looked up as a member of a struct rather than in a scope: a field name,
    /// a method name, or the name after `.` in a [`MemberExpression`].
    IdentifierName,
    /// The name of a loop in a [`LabeledStatement`], or the loop a [`BreakStatement`] or
    /// [`ContinueStatement`] jumps to. Labels are apart from every other name, so a label can
    /// share its name with a variable.
    LabelIdentifier,
    /// `self`, the receiver of the method it is in.
    SelfExpression,
    Float64Type,
    BoolType,
    StringType,
    /// The name of a struct used as a type, such as `User` in `let a: User = b;`, or as the
    /// name of a [`StructExpression`].
    TypeReference,
    IntegerLiteral,
    FloatLiteral,
    /// `true` or `false`.
    BooleanLiteral,
    /// Text between double quotes, such as `"a\n"`. Its span covers the quotes. The lexer has
    /// validated its escapes, which are decoded from the source text where needed.
    StringLiteral,
    StringInterpolation(StringInterpolation),
    /// The text of a [`StringInterpolation`] between two of its delimiters, which are the
    /// quotes and the `\(` and `)` around each interpolated expression. Its span covers only the
    /// text, as written in the source, and is empty when the delimiters touch, as between `)`
    /// and `\(` in `"\(a)\(b)"`. The lexer has validated its escapes.
    StringSegment,
    BinaryExpression(BinaryExpression),
    UnaryExpression(UnaryExpression),
    AssignmentExpression(AssignmentExpression),
    ParenthesizedExpression(ParenthesizedExpression),
    IfExpression(IfExpression),
    MatchExpression(MatchExpression),
    MatchArm(MatchArm),
    /// `_`, the pattern of a [`MatchArm`] that matches any value without naming it.
    WildcardPattern,
    CallExpression(CallExpression),
    MemberExpression(MemberExpression),
    StructExpression(StructExpression),
    FieldInitializer(FieldInitializer),
}

/// The root of a tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Program {
    /// `FunctionDeclaration`s, `StructDeclaration`s and `ImplDeclaration`s, the only
    /// declarations allowed at the top level.
    pub body: IndexRange,
}

/// A struct declaration, at the top level. Its span covers the braces.
///
/// ## Example
/// ```skank
/// struct User { name: String, age: Float64 }
/// //     ^^^^ name
/// //            ^^^^^^^^^^^^ fields[0]
/// //                          ^^^^^^^^^^^^ fields[1]
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StructDeclaration {
    /// A `BindingIdentifier`.
    pub name: NodeIndex,
    /// `FieldDeclaration`s, in source order.
    pub fields: IndexRange,
}

/// A field of a struct.
///
/// ## Example
/// ```skank
/// struct User { age: Float64 }
/// //            ^^^ name
/// //                 ^^^^^^^ type_annotation
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldDeclaration {
    /// An `IdentifierName`.
    pub name: NodeIndex,
    /// Any type.
    pub type_annotation: NodeIndex,
}

/// The methods of a struct, at the top level. Its span covers the braces.
///
/// ## Example
/// ```skank
/// impl User { fn age(&self) -> Float64 { return self.age; } }
/// //   ^^^^ target
/// //          ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ methods[0]
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImplDeclaration {
    /// A `TypeReference`.
    pub target: NodeIndex,
    /// `FunctionDeclaration`s, in source order.
    pub methods: IndexRange,
}

/// A function declaration, at the top level, nested in a function body, or a method in an
/// `ImplDeclaration`.
///
/// ## Example
/// ```skank
/// fn add(a: Float64, b: Float64) -> Float64 { return a + b; }
/// // ^^^ name
/// //    ^^^^^^^^^^^^^^^^^^^^^^^^ params
/// //                                ^^^^^^^ return_type
/// //                                        ^^^^^^^^^^^^^^^^^ body
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FunctionDeclaration {
    /// A `BindingIdentifier`, or an `IdentifierName` for a method, which is looked up as a
    /// member of its struct instead of in a scope.
    pub name: NodeIndex,
    /// A `FormalParameters`.
    pub params: NodeIndex,
    /// Any type. [`NodeIndex::NULL`] when the function returns no value.
    pub return_type: NodeIndex,
    /// A `BlockStatement`.
    pub body: NodeIndex,
}

/// The parameter list of a function. Its span covers the parentheses.
///
/// ## Example
/// ```skank
/// fn add(&self, a: Float64, b: Float64) {}
/// //     ^^^^^ receiver
/// //            ^^^^^^^^^^ items[0]
/// //                        ^^^^^^^^^^ items[1]
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormalParameters {
    /// A `SelfParameter`. [`NodeIndex::NULL`] for a function that is not a method, or a static
    /// method.
    pub receiver: NodeIndex,
    /// `FormalParameter`s, in source order.
    pub items: IndexRange,
}

/// The receiver of a method, which is always its first parameter. `&` is the only place
/// skank allows a reference.
///
/// ## Example
/// ```skank
/// fn rename(&mut self, name: String) { self.name = name; }
/// //        ^ reference
/// //         ^^^ mutable
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelfParameter {
    /// Whether the method works on the value it is called on, written `&self` or
    /// `&mut self`, rather than on a copy of it, written `self` or `mut self`.
    pub reference: bool,
    /// Whether the method can change `self`.
    pub mutable: bool,
}

/// A function parameter, which is positional and immutable, and has no default value.
///
/// ## Example
/// ```skank
/// fn negate(a: Float64) -> Float64 { return -a; }
/// //        ^ binding
/// //           ^^^^^^^ type_annotation
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormalParameter {
    /// A `BindingIdentifier`.
    pub binding: NodeIndex,
    /// Any type.
    pub type_annotation: NodeIndex,
}

/// A variable declaration.
///
/// ## Example
/// ```skank
/// let mut a: Float64 = 1;
/// //  ^^^ mutable
/// //      ^ binding
/// //         ^^^^^^^ type_annotation
/// //                   ^ init
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VariableDeclaration {
    pub mutable: bool,
    /// A `BindingIdentifier`.
    pub binding: NodeIndex,
    /// Any type. [`NodeIndex::NULL`] when the type is inferred from `init`.
    pub type_annotation: NodeIndex,
    /// Any expression.
    pub init: NodeIndex,
}

/// An assignment to a variable or a field, whose root, such as `a` in `a.b.c = 1`, must be
/// mutable. It is parsed as an expression, as in
/// yuku, but it produces no value, so the analyzer accepts it only as the expression of an
/// `ExpressionStatement`.
///
/// ## Example
/// ```skank
/// a += 1;
/// // <- target
/// //^^ operator
/// //   ^ value
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AssignmentExpression {
    /// An `IdentifierReference`, or a `MemberExpression` that the analyzer accepts only when
    /// it names a field.
    pub target: NodeIndex,
    pub operator: AssignmentOperator,
    /// Any expression.
    pub value: NodeIndex,
}

/// The operator of an [`AssignmentExpression`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssignmentOperator {
    /// `=`
    Assign,
    /// `+=`
    AddAssign,
    /// `-=`
    SubtractAssign,
    /// `*=`
    MultiplyAssign,
    /// `/=`
    DivideAssign,
    /// `%=`
    RemainderAssign,
    /// `&=`
    BitwiseAndAssign,
    /// `|=`
    BitwiseOrAssign,
    /// `^=`
    BitwiseXorAssign,
}

impl AssignmentOperator {
    /// The operator spelled by `kind`, which must be an assignment operator token.
    pub fn from_token(kind: TokenKind) -> AssignmentOperator {
        match kind {
            TokenKind::Assign => AssignmentOperator::Assign,
            TokenKind::PlusAssign => AssignmentOperator::AddAssign,
            TokenKind::MinusAssign => AssignmentOperator::SubtractAssign,
            TokenKind::StarAssign => AssignmentOperator::MultiplyAssign,
            TokenKind::SlashAssign => AssignmentOperator::DivideAssign,
            TokenKind::PercentAssign => AssignmentOperator::RemainderAssign,
            TokenKind::AmpersandAssign => AssignmentOperator::BitwiseAndAssign,
            TokenKind::PipeAssign => AssignmentOperator::BitwiseOrAssign,
            TokenKind::CaretAssign => AssignmentOperator::BitwiseXorAssign,
            _ => unreachable!("not an assignment operator: {kind:?}"),
        }
    }

    /// The token that spells the operator.
    pub fn to_token(self) -> TokenKind {
        match self {
            AssignmentOperator::Assign => TokenKind::Assign,
            AssignmentOperator::AddAssign => TokenKind::PlusAssign,
            AssignmentOperator::SubtractAssign => TokenKind::MinusAssign,
            AssignmentOperator::MultiplyAssign => TokenKind::StarAssign,
            AssignmentOperator::DivideAssign => TokenKind::SlashAssign,
            AssignmentOperator::RemainderAssign => TokenKind::PercentAssign,
            AssignmentOperator::BitwiseAndAssign => TokenKind::AmpersandAssign,
            AssignmentOperator::BitwiseOrAssign => TokenKind::PipeAssign,
            AssignmentOperator::BitwiseXorAssign => TokenKind::CaretAssign,
        }
    }
}

/// A `return` statement, which ends the function it is in.
///
/// ## Example
/// ```skank
/// return a + 1;
/// //     ^^^^^ argument
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReturnStatement {
    /// Any expression. [`NodeIndex::NULL`] for a bare `return;`.
    pub argument: NodeIndex,
}

/// A `while` statement, which runs its body for as long as its test is true, testing it
/// before each run. Braces are always required, and parentheses around the test are
/// optional, as in an `if`.
///
/// ## Example
/// ```skank
/// while a > 0 { a -= 1; }
/// //    ^^^^^ test
/// //          ^^^^^^^^^^^ body
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WhileStatement {
    /// Any expression. It is never a struct literal, unless parenthesized, because the `{`
    /// after a name would be taken for the start of the body.
    pub test: NodeIndex,
    /// A `BlockStatement`.
    pub body: NodeIndex,
}

/// A `do`-`while` statement, which runs its body, then again for as long as its test is
/// true, testing it after each run. Braces are always required, parentheses around the test
/// are optional, and the statement ends with a `;`, which its span covers.
///
/// ## Example
/// ```skank
/// do { a -= 1; } while a > 0;
/// // ^^^^^^^^^^^ body
/// //                   ^^^^^ test
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DoWhileStatement {
    /// A `BlockStatement`.
    pub body: NodeIndex,
    /// Any expression. A struct literal needs no parentheses, because no block follows it.
    pub test: NodeIndex,
}

/// A loop with a label, which a `break` or `continue` in it can name to jump to that loop
/// from inside a loop nested in it. Only a loop can have a label. Its span covers the label
/// and the loop.
///
/// ## Example
/// ```skank
/// outer: while a { while b { break outer; } }
/// // <- label
/// //     ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ body
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LabeledStatement {
    /// A `LabelIdentifier`.
    pub label: NodeIndex,
    /// A `WhileStatement` or a `DoWhileStatement`.
    pub body: NodeIndex,
}

/// A `break` statement, which ends a loop: the innermost one it is in, or the one its label
/// names.
///
/// ## Example
/// ```skank
/// break outer;
/// //    ^^^^^ label
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BreakStatement {
    /// A `LabelIdentifier`. [`NodeIndex::NULL`] for a bare `break;`.
    pub label: NodeIndex,
}

/// A `continue` statement, which ends the current run of the body of a loop, the innermost
/// one it is in, or the one its label names, and goes on to test its condition.
///
/// ## Example
/// ```skank
/// continue outer;
/// //       ^^^^^ label
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContinueStatement {
    /// A `LabelIdentifier`. [`NodeIndex::NULL`] for a bare `continue;`.
    pub label: NodeIndex,
}

/// Statements in braces, which may end with a tail: the body of a function, the consequent or
/// alternate of an `IfExpression`, or the body of a `WhileStatement` or `DoWhileStatement`.
/// Its span covers the braces.
///
/// The tail is the block's last item when it is an expression without a `;`, or an `if` or
/// `match` that is the last item, as in Rust. It is the value of the block, such as the value a function
/// body returns.
///
/// ## Example
/// ```skank
/// fn add(a: Float64, b: Float64) -> Float64 { let c = a + b; c }
/// //                                          ^^^^^^^^^^^^^^ body[0]
/// //                                                         ^ tail
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockStatement {
    /// Any statement. It never holds the tail.
    pub body: IndexRange,
    /// Any expression. [`NodeIndex::NULL`] when the block has no tail.
    pub tail: NodeIndex,
}

/// An expression evaluated for its effect, whose value, if any, is discarded. It ends with a
/// `;`, which its span covers, except when its expression is an `IfExpression` or a
/// `MatchExpression`.
///
/// ## Example
/// ```skank
/// add(1, 2);
/// // <- expression
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExpressionStatement {
    /// Any expression.
    pub expression: NodeIndex,
}

/// A string literal with expressions interpolated into it, which are converted to text.
///
/// ## Example
/// ```skank
/// let a = "x = \(x + 1)!";
/// //       ^^^^ parts[0]
/// //              ^^^^^ parts[1]
/// //                     ^ parts[2]
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StringInterpolation {
    /// `StringSegment`s and expressions in source order, starting and ending with a segment
    /// and alternating between them, so the parts at odd positions are the expressions.
    pub parts: IndexRange,
}

/// An infix operation on two operands. Every binary operator is left-associative.
///
/// ## Example
/// ```skank
/// let a = 1 + 2 * 3;
/// //      ^ left
/// //        ^ operator
/// //          ^^^^^ right
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BinaryExpression {
    /// Any expression.
    pub left: NodeIndex,
    /// Any expression.
    pub right: NodeIndex,
    pub operator: BinaryOperator,
}

/// The operator of a [`BinaryExpression`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOperator {
    /// `+`
    Add,
    /// `-`
    Subtract,
    /// `*`
    Multiply,
    /// `/`
    Divide,
    /// `%`, the remainder of a division truncated toward zero, which has the sign of `left`.
    Remainder,
    /// `==`
    Equal,
    /// `!=`
    NotEqual,
    /// `<`
    LessThan,
    /// `>`
    GreaterThan,
    /// `<=`
    LessThanEqual,
    /// `>=`
    GreaterThanEqual,
    /// `&&`, which evaluates `right` only when `left` is true.
    LogicalAnd,
    /// `||`, which evaluates `right` only when `left` is false.
    LogicalOr,
    /// `&`, on both operands converted to 32-bit signed integers.
    BitwiseAnd,
    /// `|`, on both operands converted to 32-bit signed integers.
    BitwiseOr,
    /// `^`, on both operands converted to 32-bit signed integers.
    BitwiseXor,
}

impl BinaryOperator {
    /// The operator spelled by `kind`, which must be a binary operator token.
    pub fn from_token(kind: TokenKind) -> BinaryOperator {
        match kind {
            TokenKind::Plus => BinaryOperator::Add,
            TokenKind::Minus => BinaryOperator::Subtract,
            TokenKind::Star => BinaryOperator::Multiply,
            TokenKind::Slash => BinaryOperator::Divide,
            TokenKind::Percent => BinaryOperator::Remainder,
            TokenKind::Equal => BinaryOperator::Equal,
            TokenKind::NotEqual => BinaryOperator::NotEqual,
            TokenKind::LessThan => BinaryOperator::LessThan,
            TokenKind::GreaterThan => BinaryOperator::GreaterThan,
            TokenKind::LessThanEqual => BinaryOperator::LessThanEqual,
            TokenKind::GreaterThanEqual => BinaryOperator::GreaterThanEqual,
            TokenKind::LogicalAnd => BinaryOperator::LogicalAnd,
            TokenKind::LogicalOr => BinaryOperator::LogicalOr,
            TokenKind::Ampersand => BinaryOperator::BitwiseAnd,
            TokenKind::Pipe => BinaryOperator::BitwiseOr,
            TokenKind::Caret => BinaryOperator::BitwiseXor,
            _ => unreachable!("not a binary operator: {kind:?}"),
        }
    }

    /// The token that spells the operator.
    pub fn to_token(self) -> TokenKind {
        match self {
            BinaryOperator::Add => TokenKind::Plus,
            BinaryOperator::Subtract => TokenKind::Minus,
            BinaryOperator::Multiply => TokenKind::Star,
            BinaryOperator::Divide => TokenKind::Slash,
            BinaryOperator::Remainder => TokenKind::Percent,
            BinaryOperator::Equal => TokenKind::Equal,
            BinaryOperator::NotEqual => TokenKind::NotEqual,
            BinaryOperator::LessThan => TokenKind::LessThan,
            BinaryOperator::GreaterThan => TokenKind::GreaterThan,
            BinaryOperator::LessThanEqual => TokenKind::LessThanEqual,
            BinaryOperator::GreaterThanEqual => TokenKind::GreaterThanEqual,
            BinaryOperator::LogicalAnd => TokenKind::LogicalAnd,
            BinaryOperator::LogicalOr => TokenKind::LogicalOr,
            BinaryOperator::BitwiseAnd => TokenKind::Ampersand,
            BinaryOperator::BitwiseOr => TokenKind::Pipe,
            BinaryOperator::BitwiseXor => TokenKind::Caret,
        }
    }
}

/// A prefix operation on one operand.
///
/// ## Example
/// ```skank
/// let a = -1;
/// //      ^ operator
/// //       ^ argument
/// let b = !true;
/// //      ^ operator
/// //       ^^^^ argument
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnaryExpression {
    /// Any expression.
    pub argument: NodeIndex,
    pub operator: UnaryOperator,
}

/// The operator of a [`UnaryExpression`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOperator {
    /// `-`
    Negate,
    /// `!`
    LogicalNot,
    /// `~`, on the operand converted to a 32-bit signed integer.
    BitwiseNot,
}

impl UnaryOperator {
    /// The operator spelled by `kind`, which must be a prefix operator token.
    pub fn from_token(kind: TokenKind) -> UnaryOperator {
        match kind {
            TokenKind::Minus => UnaryOperator::Negate,
            TokenKind::LogicalNot => UnaryOperator::LogicalNot,
            TokenKind::Tilde => UnaryOperator::BitwiseNot,
            _ => unreachable!("not a unary operator: {kind:?}"),
        }
    }

    /// The token that spells the operator.
    pub fn to_token(self) -> TokenKind {
        match self {
            UnaryOperator::Negate => TokenKind::Minus,
            UnaryOperator::LogicalNot => TokenKind::LogicalNot,
            UnaryOperator::BitwiseNot => TokenKind::Tilde,
        }
    }
}

/// An expression wrapped in parentheses. It is kept in the tree so that spans cover the
/// parentheses, but grouping is already encoded by the tree's shape.
///
/// ## Example
/// ```skank
/// let a = (1 + 2) * 3;
/// //       ^^^^^ expression
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParenthesizedExpression {
    /// Any expression.
    pub expression: NodeIndex,
}

/// An `if`, which runs its consequent when its test is true, and its alternate, if any,
/// otherwise. Braces are always required, and parentheses around the test are optional, as
/// in Rust. Its span ends with the last block of the chain.
///
/// It is one node for both of its uses, as in Rust. As a statement, it is the expression of an
/// `ExpressionStatement` that takes no `;` and whose span is that of the `if`, or the tail of
/// a block when it is the block's last item. As a value, its value is that of the branch that
/// runs, which is the tail of that branch's block.
///
/// ## Example
/// ```skank
/// if a > 0 { b = 1; } else if a < 0 { b = -1; } else { b = 0; }
/// // ^^^^^ test
/// //       ^^^^^^^^^^ consequent
/// //                       ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ alternate
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IfExpression {
    /// Any expression. It is never a struct literal, unless parenthesized, because the `{`
    /// after a name would be taken for the start of the consequent.
    pub test: NodeIndex,
    /// A `BlockStatement`.
    pub consequent: NodeIndex,
    /// A `BlockStatement` for `else { ... }`, or an `IfExpression` for `else if`.
    /// [`NodeIndex::NULL`] when there is no `else`.
    pub alternate: NodeIndex,
}

/// A `match`, which runs the body of the first arm with a pattern that the discriminant
/// equals, as `==` compares them. Its arms must cover every value. Like an [`IfExpression`],
/// it is a statement that takes no `;`, or produces the value of the arm that runs. Its span
/// covers the braces.
///
/// ## Example
/// ```skank
/// match a { 1, 2 => true, _ => false }
/// //    ^ discriminant
/// //        ^^^^^^^^^^^^ arms[0]
/// //                      ^^^^^^^^^^ arms[1]
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MatchExpression {
    /// Any expression. It is never a struct literal, unless parenthesized, because the `{`
    /// after a name would be taken for the start of the arms.
    pub discriminant: NodeIndex,
    /// `MatchArm`s, in source order.
    pub arms: IndexRange,
}

/// An arm of a [`MatchExpression`], which runs its body when the discriminant equals one of
/// its patterns.
///
/// ## Example
/// ```skank
/// match a { 1, -2 => true, rest => rest > 0 }
/// //        ^ patterns[0]
/// //           ^^ patterns[1]
/// //                 ^^^^ body
/// //                       ^^^^ patterns[0] of the next arm
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MatchArm {
    /// An `IntegerLiteral` or `FloatLiteral`, a `UnaryExpression` that negates one, a
    /// `StringLiteral` or a `BooleanLiteral`, each matching the value it spells. Or a
    /// `WildcardPattern`, or a `BindingIdentifier` that declares a variable holding the value,
    /// which match any value and are the only pattern of their arm.
    pub patterns: IndexRange,
    /// A `BlockStatement`, whose tail is the value of the arm, or any other expression, which
    /// is the value.
    pub body: NodeIndex,
}

/// A function call, with arguments passed by position.
///
/// ## Example
/// ```skank
/// add(1, 2)
/// // <- callee
/// //  ^ arguments[0]
/// //     ^ arguments[1]
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallExpression {
    /// Any expression. The analyzer accepts only a name that refers to a function, or a
    /// `MemberExpression` that names a method.
    pub callee: NodeIndex,
    /// Any expressions, in source order.
    pub arguments: IndexRange,
}

/// An access to a field or a method, as in yuku, where the property is always a name.
///
/// ## Example
/// ```skank
/// user.name
/// // <- object
/// //   ^^^^ property
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemberExpression {
    /// Any expression. The analyzer also accepts an `IdentifierReference` naming a struct, when
    /// the property is a static method.
    pub object: NodeIndex,
    /// An `IdentifierName`.
    pub property: NodeIndex,
}

/// A struct literal, which sets every field of the struct in declaration order.
///
/// ## Example
/// ```skank
/// User { name: "Nick", age: 40 }
/// // <- name
/// //     ^^^^^^^^^^^^ fields[0]
/// //                   ^^^^^^^ fields[1]
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StructExpression {
    /// A `TypeReference`.
    pub name: NodeIndex,
    /// `FieldInitializer`s, in source order.
    pub fields: IndexRange,
}

/// A field of a struct literal and its value.
///
/// ## Example
/// ```skank
/// User { age: 40 }
/// //     ^^^ name
/// //          ^^ value
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldInitializer {
    /// An `IdentifierName`.
    pub name: NodeIndex,
    /// Any expression.
    pub value: NodeIndex,
}
