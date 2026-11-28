use crate::analyzer::{Semantic, StructId, Type};
use crate::ast::{
    AssignmentExpression, AssignmentOperator, BinaryExpression, BinaryOperator, CallExpression,
    DoWhileStatement, FunctionDeclaration, IfExpression, MatchExpression, MemberExpression, Node,
    NodeIndex, ReturnStatement, StringInterpolation, StructExpression, Tree, UnaryExpression,
    UnaryOperator, VariableDeclaration, WhileStatement,
};
use crate::keyword::RESERVED_WORD;

use super::{Destination, INDENT};

/// Generates Swift code meant to be compiled as `main.swift`: every function and struct,
/// followed by a call to `main`, which is the only top-level code. It imports the skank runtime
/// module only when it uses the runtime. A skank struct is a Swift struct, which is a value
/// already, so it is never copied explicitly.
pub(super) fn generate(tree: &Tree<'_>, semantic: &Semantic) -> String {
    let Node::Program(program) = *tree.node(tree.root) else {
        unreachable!("the root is a program");
    };
    let mut generator = Swift {
        tree,
        semantic,
        output: String::with_capacity(tree.source().len()),
        depth: 0,
        uses_runtime: false,
        receiver: "self",
        matches: 0,
    };
    for &declaration in tree.children(program.body) {
        match *tree.node(declaration) {
            Node::FunctionDeclaration(function) => {
                generator.emit_function_declaration(function);
            }
            Node::StructDeclaration(_) => {
                let id = super::declared_struct(tree, semantic, declaration);
                generator.emit_struct(id);
            }
            // its methods are emitted in its struct
            Node::ImplDeclaration(_) => continue,
            _ => unreachable!("not a top-level declaration: {declaration:?}"),
        }
        generator.output.push_str("\n\n");
    }
    generator.output.push_str("main()\n");
    if generator.uses_runtime {
        generator.output.insert_str(0, "import skank\n\n");
    }
    generator.output
}

struct Swift<'a, 'source> {
    tree: &'a Tree<'source>,
    semantic: &'a Semantic,
    output: String,
    /// The number of blocks enclosing the current statement.
    depth: u32,
    /// Whether the output calls the skank runtime, so it must import it.
    uses_runtime: bool,
    /// What `self` is emitted as in the current method: `self`, or the method's copy of it,
    /// see [`super::copies_self`].
    receiver: &'static str,
    /// The number of `match`es that have a copy of their discriminant so far, which numbers
    /// the next one, see [`super::MATCH_SUBJECT`].
    matches: u32,
}

impl Swift<'_, '_> {
    /// Emits a struct with a stored property for every field, which gives it a memberwise
    /// initializer with a label for every field, followed by `==` and every method.
    ///
    /// `==` is written out rather than synthesized, because the synthesized one compares
    /// strings as Swift does, which skank does not, see [`Swift::emit_string_equality`].
    fn emit_struct(&mut self, id: StructId) {
        let tree = self.tree;
        let semantic = self.semantic;
        let fields = &semantic.struct_info(id).fields;

        self.output.push_str("struct ");
        self.emit_struct_name(id);
        self.output.push_str(": Equatable {\n");
        self.depth += 1;

        for field in fields {
            self.emit_indent();
            self.output.push_str("var ");
            self.emit_name(field.name);
            self.output.push_str(": ");
            self.emit_value_type(field.field_type);
            self.output.push('\n');
        }
        if !fields.is_empty() {
            self.output.push('\n');
        }

        self.emit_indent();
        self.output.push_str("static func == (left: ");
        self.emit_struct_name(id);
        self.output.push_str(", right: ");
        self.emit_struct_name(id);
        self.output.push_str(") -> Bool {\n");
        self.depth += 1;
        self.emit_indent();
        self.output.push_str("return ");
        if fields.is_empty() {
            self.output.push_str("true");
        }
        for (position, field) in fields.iter().enumerate() {
            if position > 0 {
                self.output.push_str(" && ");
            }
            self.output.push_str("left.");
            self.emit_name(field.name);
            if field.field_type == Type::String {
                self.output.push_str(".unicodeScalars.elementsEqual(right.");
                self.emit_name(field.name);
                self.output.push_str(".unicodeScalars)");
            } else {
                self.output.push_str(" == right.");
                self.emit_name(field.name);
            }
        }
        self.output.push('\n');
        self.depth -= 1;
        self.emit_indent();
        self.output.push_str("}\n");

        for &method in super::methods(tree, semantic, id) {
            self.output.push('\n');
            self.emit_indent();
            self.emit_method(super::function(tree, method));
            self.output.push('\n');
        }

        self.depth -= 1;
        self.output.push('}');
    }

    /// Emits a method, without a line break after its closing brace. A method without `self`
    /// is static, and one that takes `&mut self` is mutating. One that takes `mut self` and
    /// changes it starts by copying `self`, which is a value, into a variable.
    fn emit_method(&mut self, declaration: FunctionDeclaration) {
        match super::receiver(self.tree, declaration) {
            None => self.output.push_str("static "),
            Some(receiver) if receiver.reference && receiver.mutable => {
                self.output.push_str("mutating ");
            }
            Some(_) => {}
        }
        let copies_self = super::copies_self(self.tree, self.semantic, declaration);
        let saved = self.receiver;
        self.receiver = if copies_self {
            super::SELF_COPY
        } else {
            "self"
        };
        let prologue = copies_self.then_some("var skankReceiver = self");
        self.emit_function_with(declaration, prologue);
        self.receiver = saved;
    }

    /// Emits a function, without a line break after its closing brace. Each parameter has no
    /// argument label, written `_`, so that calls pass arguments by position, as skank does.
    fn emit_function_declaration(&mut self, declaration: FunctionDeclaration) {
        self.emit_function_with(declaration, None);
    }

    /// Emits a function whose body starts with the `prologue` line, if any, see
    /// [`Swift::emit_block`].
    fn emit_function_with(&mut self, declaration: FunctionDeclaration, prologue: Option<&str>) {
        let tree = self.tree;
        self.output.push_str("func ");
        self.emit_name(declaration.name);
        self.output.push('(');
        for (position, &parameter) in super::parameters(tree, declaration.params)
            .iter()
            .enumerate()
        {
            let Node::FormalParameter(formal) = *tree.node(parameter) else {
                unreachable!("a parameter list holds parameters");
            };
            if position > 0 {
                self.output.push_str(", ");
            }
            self.output.push_str("_ ");
            self.emit_name(formal.binding);
            self.output.push_str(": ");
            self.emit_type(formal.type_annotation);
        }
        self.output.push(')');
        if !declaration.return_type.is_null() {
            self.output.push_str(" -> ");
            self.emit_type(declaration.return_type);
        }
        self.output.push(' ');
        self.emit_block_into(
            declaration.body,
            Destination::of_body(declaration),
            prologue,
        );
    }

    /// Emits the braces of a block whose value is discarded, see [`Swift::emit_block_into`].
    fn emit_block(&mut self, body: NodeIndex, prologue: Option<&str>) {
        self.emit_block_into(body, Destination::Discard, prologue);
    }

    /// Emits the braces of a block, a function body or a branch of an `if`, around the
    /// statements that can run, see [`super::reachable_statements`], after the `prologue` line,
    /// if any, and followed by its tail, if it can run, whose value goes to `destination`.
    fn emit_block_into(
        &mut self,
        body: NodeIndex,
        destination: Destination,
        prologue: Option<&str>,
    ) {
        let statements = super::reachable_statements(self.tree, body);
        let tail = super::block_tail(self.tree, body);
        if statements.is_empty() && tail.is_none() && prologue.is_none() {
            self.output.push_str("{}");
            return;
        }
        self.output.push_str("{\n");
        self.depth += 1;
        if let Some(prologue) = prologue {
            self.emit_indent();
            self.output.push_str(prologue);
            self.output.push('\n');
        }
        for &statement in statements {
            self.emit_statement(statement);
        }
        if let Some(tail) = tail {
            self.emit_tail(tail, destination);
        }
        self.depth -= 1;
        self.emit_indent();
        self.output.push('}');
    }

    /// Emits the tail of a block on lines of its own, sending its value to `destination`.
    fn emit_tail(&mut self, tail: NodeIndex, destination: Destination) {
        self.emit_indent();
        if matches!(
            self.tree.node(tail),
            Node::IfExpression(_) | Node::MatchExpression(_)
        ) {
            self.emit_block_like(tail, destination);
            self.output.push('\n');
            return;
        }
        match destination {
            Destination::Discard => self.emit_expression(tail),
            Destination::Return => {
                self.output.push_str("return ");
                self.emit_expression(tail);
            }
            Destination::Assign { target, operator } => {
                self.emit_assignment_expression(AssignmentExpression {
                    target,
                    operator,
                    value: tail,
                });
            }
            Destination::Initialize(binding) => {
                self.emit_name(binding);
                self.output.push_str(" = ");
                self.emit_expression(tail);
            }
        }
        self.output.push('\n');
    }

    fn emit_indent(&mut self) {
        for _ in 0..self.depth {
            self.output.push_str(INDENT);
        }
    }

    /// Emits a statement on lines of its own.
    fn emit_statement(&mut self, node: NodeIndex) {
        self.emit_indent();
        match *self.tree.node(node) {
            Node::VariableDeclaration(declaration) => self.emit_variable_declaration(declaration),
            Node::FunctionDeclaration(declaration) => {
                self.emit_function_declaration(declaration);
                self.output.push('\n');
            }
            Node::ExpressionStatement(statement) => {
                self.emit_expression_statement(statement.expression);
                self.output.push('\n');
            }
            Node::ReturnStatement(statement) => self.emit_return_statement(statement),
            Node::WhileStatement(_) | Node::DoWhileStatement(_) => self.emit_loop(node),
            Node::LabeledStatement(statement) => {
                self.emit_name(statement.label);
                self.output.push_str(": ");
                self.emit_loop(statement.body);
            }
            Node::BreakStatement(statement) => self.emit_jump("break", statement.label),
            Node::ContinueStatement(statement) => self.emit_jump("continue", statement.label),
            Node::Program(_)
            | Node::BlockStatement(_)
            | Node::StructDeclaration(_)
            | Node::FieldDeclaration(_)
            | Node::ImplDeclaration(_)
            | Node::SelfParameter(_)
            | Node::IdentifierName
            | Node::LabelIdentifier
            | Node::SelfExpression
            | Node::TypeReference
            | Node::MemberExpression(_)
            | Node::StructExpression(_)
            | Node::FieldInitializer(_)
            | Node::FormalParameters(_)
            | Node::FormalParameter(_)
            | Node::CallExpression(_)
            | Node::AssignmentExpression(_)
            | Node::BindingIdentifier
            | Node::IdentifierReference
            | Node::Float64Type
            | Node::BoolType
            | Node::StringType
            | Node::IntegerLiteral
            | Node::FloatLiteral
            | Node::BooleanLiteral
            | Node::StringLiteral
            | Node::StringInterpolation(_)
            | Node::StringSegment
            | Node::BinaryExpression(_)
            | Node::UnaryExpression(_)
            | Node::ParenthesizedExpression(_)
            | Node::IfExpression(_)
            | Node::MatchExpression(_)
            | Node::MatchArm(_)
            | Node::WildcardPattern => unreachable!("not a statement: {node:?}"),
        }
    }

    /// Emits the expression of an expression statement, without a line break after it. An `if`
    /// or `match` is emitted as a statement, and so is an assignment of the value of one, which
    /// assigns in each branch, see [`Destination`].
    fn emit_expression_statement(&mut self, expression: NodeIndex) {
        match *self.tree.node(expression) {
            Node::IfExpression(_) | Node::MatchExpression(_) => {
                self.emit_block_like(expression, Destination::Discard);
            }
            Node::AssignmentExpression(assignment) => match *self.tree.node(assignment.value) {
                Node::IfExpression(_) | Node::MatchExpression(_) => {
                    let destination = Destination::Assign {
                        target: assignment.target,
                        operator: assignment.operator,
                    };
                    self.emit_block_like(assignment.value, destination);
                }
                _ => self.emit_assignment_expression(assignment),
            },
            _ => self.emit_expression(expression),
        }
    }

    /// Emits a variable declaration. Swift warns about a local `var` that is never assigned,
    /// so a `let mut` that is never assigned becomes a `let`.
    ///
    /// A variable initialized by an `if` or `match` is declared without a value, with its type, and each
    /// branch of the `if` after it initializes it, see [`Destination`]. Swift accepts this for
    /// a `let` too, as each path initializes it once.
    fn emit_variable_declaration(&mut self, declaration: VariableDeclaration) {
        let symbol = self.semantic.node_symbol(declaration.binding);
        let is_var = declaration.mutable && self.semantic.symbol_usage(symbol).assigned;
        self.output.push_str(if is_var { "var " } else { "let " });
        self.emit_name(declaration.binding);
        if !matches!(
            self.tree.node(declaration.init),
            Node::IfExpression(_) | Node::MatchExpression(_)
        ) {
            if !declaration.type_annotation.is_null() {
                self.output.push_str(": ");
                self.emit_type(declaration.type_annotation);
            }
            self.output.push_str(" = ");
            self.emit_expression(declaration.init);
            self.output.push('\n');
            return;
        }
        self.output.push_str(": ");
        self.emit_value_type(self.semantic.symbol_type(symbol));
        self.output.push('\n');
        self.emit_indent();
        self.emit_block_like(
            declaration.init,
            Destination::Initialize(declaration.binding),
        );
        self.output.push('\n');
    }

    /// Emits an `if`, without a line break after its last brace, sending the value of each
    /// branch to `destination`. The condition is wrapped in
    /// `Bool(...)`, because Swift warns that a branch "will never be executed" when it can work
    /// out the condition at compile time, such as `!true` or a local constant, and it cannot see
    /// through the `Bool` initializer. The analyzer could not tell every such condition apart,
    /// since Swift also follows the values of local variables.
    fn emit_if(&mut self, expression: IfExpression, destination: Destination) {
        self.output.push_str("if Bool(");
        self.emit_expression(expression.test);
        self.output.push_str(") ");
        self.emit_block_into(expression.consequent, destination, None);
        if expression.alternate.is_null() {
            return;
        }
        self.output.push_str(" else ");
        match *self.tree.node(expression.alternate) {
            Node::IfExpression(alternate) => self.emit_if(alternate, destination),
            _ => self.emit_block_into(expression.alternate, destination, None),
        }
    }

    /// Emits the `if` or `match` at `node`, without a line break after its last brace, sending
    /// the value of each branch to `destination`.
    fn emit_block_like(&mut self, node: NodeIndex, destination: Destination) {
        match *self.tree.node(node) {
            Node::IfExpression(expression) => self.emit_if(expression, destination),
            Node::MatchExpression(expression) => self.emit_match(expression, destination),
            _ => unreachable!("neither an if nor a match: {node:?}"),
        }
    }

    /// Emits a `match` as an `if` chain, without a line break after its last brace, sending
    /// the value of each arm to `destination`. The chain tests the discriminant against each
    /// pattern with `==`, comparing strings by their
    /// Unicode scalars, as skank's `==` does, rather than with the target's own
    /// matching construct, which may compare differently.
    ///
    /// The discriminant is read where it is when it is a name. Anything else is evaluated once,
    /// into a copy declared before the chain, see [`super::MATCH_SUBJECT`]. The analyzer
    /// requires the arms to cover every value, so the last arm runs whenever no other does: it
    /// is the `else` of the chain, or a `do` block when it is the only arm. A name
    /// pattern declares its variable at the start of its arm.
    fn emit_match(&mut self, expression: MatchExpression, destination: Destination) {
        let tree = self.tree;
        // The text of the discriminant, emitted once and then copied into every test.
        let subject = match *tree.node(expression.discriminant) {
            Node::IdentifierReference => {
                let start = self.output.len();
                self.emit_expression(expression.discriminant);
                self.output.split_off(start)
            }
            _ => {
                let name = format!("{}{}", super::MATCH_SUBJECT, self.matches);
                self.matches += 1;
                self.output.push_str("let ");
                self.output.push_str(&name);
                self.output.push_str(" = ");
                self.emit_expression(expression.discriminant);
                self.output.push('\n');
                self.emit_indent();
                name
            }
        };
        let is_string = self.semantic.node_type(expression.discriminant) == Type::String;

        let arms = tree.children(expression.arms);
        for (position, &arm) in arms.iter().enumerate() {
            let arm = super::match_arm(tree, arm);
            let patterns = tree.children(arm.patterns);
            if position > 0 {
                self.output.push_str(" else ");
            }
            if position + 1 < arms.len() {
                self.output.push_str("if Bool(");
                for (index, &pattern) in patterns.iter().enumerate() {
                    if index > 0 {
                        self.output.push_str(" || ");
                    }
                    if is_string {
                        // skank compares strings by their Unicode scalars, see
                        // Swift::emit_string_equality.
                        self.output.push_str(&subject);
                        self.output.push_str(".unicodeScalars.elementsEqual(");
                        self.emit_expression(pattern);
                        self.output.push_str(".unicodeScalars)");
                    } else {
                        self.output.push_str(&subject);
                        self.output.push_str(" == ");
                        self.emit_expression(pattern);
                    }
                }
                self.output.push_str(") ");
            } else if position == 0 {
                self.output.push_str("do ");
            }

            let prologue = match *tree.node(patterns[0]) {
                Node::BindingIdentifier => {
                    let start = self.output.len();
                    self.emit_name(patterns[0]);
                    let binding = self.output.split_off(start);
                    Some(format!("let {binding} = {subject}"))
                }
                _ => None,
            };
            self.emit_arm_body(arm.body, destination, prologue.as_deref());
        }
    }

    /// Emits the body of a `match` arm in braces, after the `prologue` line, if any, sending
    /// its value to `destination`. A body that is not a block is the tail of the braces.
    fn emit_arm_body(&mut self, body: NodeIndex, destination: Destination, prologue: Option<&str>) {
        if let Node::BlockStatement(_) = *self.tree.node(body) {
            self.emit_block_into(body, destination, prologue);
            return;
        }
        self.output.push_str("{\n");
        self.depth += 1;
        if let Some(prologue) = prologue {
            self.emit_indent();
            self.output.push_str(prologue);
            self.output.push('\n');
        }
        self.emit_tail(body, destination);
        self.depth -= 1;
        self.emit_indent();
        self.output.push('}');
    }

    /// Emits a `while` or `do`-`while`, through the end of its line.
    fn emit_loop(&mut self, node: NodeIndex) {
        match *self.tree.node(node) {
            Node::WhileStatement(statement) => {
                self.emit_while_statement(statement);
                self.output.push('\n');
            }
            Node::DoWhileStatement(statement) => {
                self.emit_do_while_statement(statement);
                self.output.push('\n');
            }
            _ => unreachable!("not a loop: {node:?}"),
        }
    }

    /// Emits a `break` or `continue`, named by `keyword`, with its `label`, if any, through the
    /// end of its line.
    fn emit_jump(&mut self, keyword: &str, label: NodeIndex) {
        self.output.push_str(keyword);
        if !label.is_null() {
            self.output.push(' ');
            self.emit_name(label);
        }
        self.output.push('\n');
    }

    /// Emits a `while`, with its test in `Bool(...)` as in an `if`, see
    /// [`Self::emit_if`].
    fn emit_while_statement(&mut self, statement: WhileStatement) {
        self.output.push_str("while Bool(");
        self.emit_expression(statement.test);
        self.output.push_str(") ");
        self.emit_block(statement.body, None);
    }

    /// Emits a `do`-`while` as a `repeat`-`while`, with its test in `Bool(...)` as in an `if`,
    /// see [`Self::emit_if`].
    fn emit_do_while_statement(&mut self, statement: DoWhileStatement) {
        self.output.push_str("repeat ");
        self.emit_block(statement.body, None);
        self.output.push_str(" while Bool(");
        self.emit_expression(statement.test);
        self.output.push(')');
    }

    /// Emits a `return`, through the end of its line. One that returns the value of an `if`
    /// or `match` returns in each branch, see [`Destination`].
    fn emit_return_statement(&mut self, statement: ReturnStatement) {
        if !statement.argument.is_null()
            && matches!(
                self.tree.node(statement.argument),
                Node::IfExpression(_) | Node::MatchExpression(_)
            )
        {
            self.emit_block_like(statement.argument, Destination::Return);
            self.output.push('\n');
            return;
        }
        self.output.push_str("return");
        if !statement.argument.is_null() {
            self.output.push(' ');
            self.emit_expression(statement.argument);
        }
        self.output.push('\n');
    }

    fn emit_assignment_expression(&mut self, expression: AssignmentExpression) {
        self.emit_expression(expression.target);
        let operator = match expression.operator {
            AssignmentOperator::Assign => " = ",
            AssignmentOperator::AddAssign => " += ",
            AssignmentOperator::SubtractAssign => " -= ",
            AssignmentOperator::MultiplyAssign => " *= ",
            AssignmentOperator::DivideAssign => " /= ",
            // Double has no `%=`, see emit_binary_expression.
            AssignmentOperator::RemainderAssign => {
                self.output
                    .push_str(".formTruncatingRemainder(dividingBy: ");
                self.emit_expression(expression.value);
                self.output.push(')');
                return;
            }
            AssignmentOperator::BitwiseAndAssign => {
                return self.emit_bitwise_assignment(expression, "&");
            }
            AssignmentOperator::BitwiseOrAssign => {
                return self.emit_bitwise_assignment(expression, "|");
            }
            AssignmentOperator::BitwiseXorAssign => {
                return self.emit_bitwise_assignment(expression, "^");
            }
        };
        self.output.push_str(operator);
        self.emit_expression(expression.value);
    }

    /// Emits the rest of `target = target operator value`, after the target, for a compound
    /// bitwise assignment. Double has no `&=`, `|=` or `^=`, see
    /// [`Swift::emit_bitwise_expression`]. The target is a name or a field, which reads the
    /// same when emitted twice.
    fn emit_bitwise_assignment(&mut self, expression: AssignmentExpression, operator: &str) {
        self.output.push_str(" = ");
        self.emit_bitwise_expression(expression.target, operator, expression.value);
    }

    /// Emits a call. The callee is a name, or a member access that names a method.
    fn emit_call_expression(&mut self, expression: CallExpression) {
        let tree = self.tree;
        self.emit_expression(expression.callee);
        self.output.push('(');
        for (position, &argument) in tree.children(expression.arguments).iter().enumerate() {
            if position > 0 {
                self.output.push_str(", ");
            }
            self.emit_expression(argument);
        }
        self.output.push(')');
    }

    /// Emits a member access, on a value, or on a struct for a static method.
    fn emit_member_expression(&mut self, expression: MemberExpression) {
        self.emit_expression(expression.object);
        self.output.push('.');
        self.emit_name(expression.property);
    }

    /// Emits a struct literal as a call to the memberwise initializer, whose labels are the
    /// field names in declaration order, the order the analyzer requires of the fields. A label
    /// can be any reserved word but `inout` and `_` without backticks, and Swift warns about
    /// backticks that are not needed.
    fn emit_struct_expression(&mut self, expression: StructExpression) {
        let tree = self.tree;
        self.emit_struct_name(super::type_struct(self.semantic, expression.name));
        self.output.push('(');
        for (position, &field) in tree.children(expression.fields).iter().enumerate() {
            let Node::FieldInitializer(field) = *tree.node(field) else {
                unreachable!("a struct literal holds field initializers");
            };
            if position > 0 {
                self.output.push_str(", ");
            }
            let label = tree.text(field.name);
            if matches!(label, "inout" | "_") {
                self.output.push('`');
                self.output.push_str(label);
                self.output.push('`');
            } else {
                self.output.push_str(label);
            }
            self.output.push_str(": ");
            self.emit_expression(field.value);
        }
        self.output.push(')');
    }

    /// Emits the Swift spelling of `value_type`.
    fn emit_value_type(&mut self, value_type: Type) {
        match value_type {
            Type::Float64 => self.output.push_str("Double"),
            Type::Bool => self.output.push_str("Bool"),
            Type::String => self.output.push_str("String"),
            Type::Struct(id) => self.emit_struct_name(id),
            Type::Unresolved | Type::Error => {
                unreachable!("codegen runs on error-free trees only")
            }
            Type::Void => unreachable!("no value has the type Void"),
        }
    }

    /// Emits the name of a struct. A name that Swift reserves, or that would hide a type the
    /// generated code uses, is prefixed with the word no skank name may contain, which keeps it
    /// from colliding.
    fn emit_struct_name(&mut self, id: StructId) {
        let name = super::struct_name(self.tree, self.semantic, id);
        if is_reserved(name) || matches!(name, "Double" | "Equatable") {
            self.output.push_str(RESERVED_WORD);
        }
        self.output.push_str(name);
    }

    /// Emits the name at `node`, in backticks when Swift reserves it.
    fn emit_name(&mut self, node: NodeIndex) {
        let name = self.tree.text(node);
        if is_reserved(name) {
            self.output.push('`');
            self.output.push_str(name);
            self.output.push('`');
        } else {
            self.output.push_str(name);
        }
    }

    fn emit_type(&mut self, node: NodeIndex) {
        match *self.tree.node(node) {
            Node::TypeReference => {
                self.emit_struct_name(super::type_struct(self.semantic, node));
            }
            Node::Float64Type => self.output.push_str("Double"),
            Node::BoolType => self.output.push_str("Bool"),
            Node::StringType => self.output.push_str("String"),
            Node::Program(_)
            | Node::FunctionDeclaration(_)
            | Node::FormalParameters(_)
            | Node::FormalParameter(_)
            | Node::ReturnStatement(_)
            | Node::ExpressionStatement(_)
            | Node::IfExpression(_)
            | Node::MatchExpression(_)
            | Node::MatchArm(_)
            | Node::WildcardPattern
            | Node::WhileStatement(_)
            | Node::DoWhileStatement(_)
            | Node::LabeledStatement(_)
            | Node::BreakStatement(_)
            | Node::ContinueStatement(_)
            | Node::BlockStatement(_)
            | Node::CallExpression(_)
            | Node::VariableDeclaration(_)
            | Node::AssignmentExpression(_)
            | Node::BindingIdentifier
            | Node::IdentifierReference
            | Node::IntegerLiteral
            | Node::FloatLiteral
            | Node::BooleanLiteral
            | Node::StringLiteral
            | Node::StringInterpolation(_)
            | Node::StringSegment
            | Node::BinaryExpression(_)
            | Node::UnaryExpression(_)
            | Node::ParenthesizedExpression(_)
            | Node::StructDeclaration(_)
            | Node::FieldDeclaration(_)
            | Node::ImplDeclaration(_)
            | Node::SelfParameter(_)
            | Node::IdentifierName
            | Node::LabelIdentifier
            | Node::SelfExpression
            | Node::MemberExpression(_)
            | Node::StructExpression(_)
            | Node::FieldInitializer(_) => unreachable!("not a type: {node:?}"),
        }
    }

    fn emit_expression(&mut self, node: NodeIndex) {
        match *self.tree.node(node) {
            Node::SelfExpression => self.output.push_str(self.receiver),
            Node::IdentifierReference => match super::type_object(self.tree, self.semantic, node) {
                Some(id) => self.emit_struct_name(id),
                None => self.emit_name(node),
            },
            Node::MemberExpression(expression) => self.emit_member_expression(expression),
            Node::StructExpression(expression) => self.emit_struct_expression(expression),
            // Swift infers `1` as an Int, so an integer literal gets a fractional part to stay
            // a Double.
            Node::IntegerLiteral => {
                self.output.push_str(self.tree.text(node));
                self.output.push_str(".0");
            }
            Node::FloatLiteral => self.output.push_str(self.tree.text(node)),
            // spelled the same in every target
            Node::BooleanLiteral => self.output.push_str(self.tree.text(node)),
            // Swift has every skank escape, with the same meaning and the same limits on
            // `\u{...}`, so a literal is copied as written.
            Node::StringLiteral => self.output.push_str(self.tree.text(node)),
            Node::StringInterpolation(interpolation) => {
                self.emit_string_interpolation(interpolation)
            }
            Node::BinaryExpression(expression) => self.emit_binary_expression(expression),
            Node::UnaryExpression(expression) => self.emit_unary_expression(expression),
            Node::CallExpression(expression) => self.emit_call_expression(expression),
            Node::AssignmentExpression(expression) => self.emit_assignment_expression(expression),
            // the tree's shape already holds the grouping, see super::operand
            Node::ParenthesizedExpression(expression) => {
                self.emit_expression(expression.expression)
            }
            // An `if` or `match` is emitted as a statement, see Destination, and a pattern as
            // part of the `if` chain of its `match`.
            Node::IfExpression(_) | Node::MatchExpression(_) => {
                unreachable!("an `if` or `match` is not emitted as an expression")
            }
            Node::MatchArm(_) | Node::WildcardPattern => {
                unreachable!("not an expression: {node:?}")
            }
            Node::Program(_)
            | Node::FunctionDeclaration(_)
            | Node::FormalParameters(_)
            | Node::FormalParameter(_)
            | Node::ReturnStatement(_)
            | Node::ExpressionStatement(_)
            | Node::WhileStatement(_)
            | Node::DoWhileStatement(_)
            | Node::LabeledStatement(_)
            | Node::BreakStatement(_)
            | Node::ContinueStatement(_)
            | Node::BlockStatement(_)
            | Node::VariableDeclaration(_)
            | Node::BindingIdentifier
            | Node::Float64Type
            | Node::BoolType
            | Node::StringType
            | Node::StringSegment
            | Node::StructDeclaration(_)
            | Node::FieldDeclaration(_)
            | Node::ImplDeclaration(_)
            | Node::SelfParameter(_)
            | Node::IdentifierName
            | Node::LabelIdentifier
            | Node::TypeReference
            | Node::FieldInitializer(_) => unreachable!("not an expression: {node:?}"),
        }
    }

    fn emit_binary_expression(&mut self, expression: BinaryExpression) {
        let operator = match expression.operator {
            BinaryOperator::Add => "+",
            BinaryOperator::Subtract => "-",
            BinaryOperator::Multiply => "*",
            BinaryOperator::Divide => "/",
            // Double has no `%`. truncatingRemainder is the remainder with the sign of the
            // dividend, as `%` gives in Rust, Kotlin and TypeScript.
            BinaryOperator::Remainder => {
                self.emit_operand(expression.left);
                self.output.push_str(".truncatingRemainder(dividingBy: ");
                self.emit_expression(expression.right);
                self.output.push(')');
                return;
            }
            BinaryOperator::Equal | BinaryOperator::NotEqual
                if self.semantic.node_type(expression.left) == Type::String =>
            {
                self.emit_string_equality(expression);
                return;
            }
            BinaryOperator::Equal => "==",
            BinaryOperator::NotEqual => "!=",
            BinaryOperator::LessThan => "<",
            BinaryOperator::GreaterThan => ">",
            BinaryOperator::LessThanEqual => "<=",
            BinaryOperator::GreaterThanEqual => ">=",
            BinaryOperator::LogicalAnd => "&&",
            BinaryOperator::LogicalOr => "||",
            BinaryOperator::BitwiseAnd | BinaryOperator::BitwiseOr | BinaryOperator::BitwiseXor => {
                let operator = bitwise_operator(expression.operator).expect("a bitwise operator");
                self.emit_bitwise_expression(expression.left, operator, expression.right);
                return;
            }
        };
        self.emit_operand(expression.left);
        self.output.push(' ');
        self.output.push_str(operator);
        self.output.push(' ');
        self.emit_operand(expression.right);
    }

    /// Emits `==` or `!=` between two strings as a comparison of their Unicode scalars. Swift's
    /// own `==` on strings also holds for canonically equivalent ones, such as `"\u{E9}"` and
    /// `"e\u{301}"`, which Kotlin and TypeScript tell apart, as skank does.
    fn emit_string_equality(&mut self, expression: BinaryExpression) {
        if expression.operator == BinaryOperator::NotEqual {
            self.output.push('!');
        }
        self.emit_operand(expression.left);
        self.output.push_str(".unicodeScalars.elementsEqual(");
        self.emit_expression(expression.right);
        self.output.push_str(".unicodeScalars)");
    }

    /// Emits a string with interpolations. Its segments are copied as written, as a string
    /// literal is. Swift converts a Double to text differently from skank, such as `3.0` for
    /// `3`, so a Float64 is converted by the runtime's `formatNumber`. Bool and String are
    /// converted the same way in every target.
    fn emit_string_interpolation(&mut self, interpolation: StringInterpolation) {
        let tree = self.tree;
        self.output.push('"');
        for (position, &part) in tree.children(interpolation.parts).iter().enumerate() {
            // segments are at the even positions, see StringInterpolation::parts
            if position % 2 == 0 {
                self.output.push_str(tree.text(part));
                continue;
            }
            self.output.push_str("\\(");
            if self.semantic.node_type(part) == Type::Float64 {
                self.uses_runtime = true;
                self.output.push_str("skank.formatNumber(");
                self.emit_expression(part);
                self.output.push(')');
            } else {
                self.emit_expression(part);
            }
            self.output.push(')');
        }
        self.output.push('"');
    }

    /// Emits the operand of an operation, wrapped in parentheses when it is an operation
    /// itself, see [`super::operand`].
    fn emit_operand(&mut self, node: NodeIndex) {
        let (node, parenthesize) = super::operand(self.tree, node);
        if parenthesize {
            self.output.push('(');
            self.emit_expression(node);
            self.output.push(')');
        } else {
            self.emit_expression(node);
        }
    }

    /// Emits `left operator right` for a bitwise `operator` of Swift, `&`, `|` or `^`. Double
    /// has none, so the operation is on Int32 operands, see [`Swift::emit_int32`], and its
    /// result is converted back to Double.
    fn emit_bitwise_expression(&mut self, left: NodeIndex, operator: &str, right: NodeIndex) {
        self.output.push_str("Double(");
        self.emit_int32_operation(left, operator, right);
        self.output.push(')');
    }

    fn emit_int32_operation(&mut self, left: NodeIndex, operator: &str, right: NodeIndex) {
        self.emit_int32(left);
        self.output.push(' ');
        self.output.push_str(operator);
        self.output.push(' ');
        self.emit_int32(right);
    }

    /// Emits the Float64 at `node` as an Int32, converted by the runtime's `toInt32`, which
    /// wraps it as ECMAScript does where Swift's `Int32(_:)` would trap. A bitwise operation is
    /// emitted on Int32 operands as it is instead, since converting its Int32 result to Double
    /// and back would give the same Int32. It is wrapped in parentheses, which spell out the
    /// grouping of the skank tree, see [`super::operand`], and keep `~` from joining another
    /// `~` into the single operator `~~`.
    fn emit_int32(&mut self, node: NodeIndex) {
        let (node, _) = super::operand(self.tree, node);
        match *self.tree.node(node) {
            Node::BinaryExpression(expression)
                if let Some(operator) = bitwise_operator(expression.operator) =>
            {
                self.output.push('(');
                self.emit_int32_operation(expression.left, operator, expression.right);
                self.output.push(')');
            }
            Node::UnaryExpression(expression)
                if expression.operator == UnaryOperator::BitwiseNot =>
            {
                self.output.push_str("(~");
                self.emit_int32(expression.argument);
                self.output.push(')');
            }
            _ => {
                self.uses_runtime = true;
                self.output.push_str("skank.toInt32(");
                self.emit_expression(node);
                self.output.push(')');
            }
        }
    }

    fn emit_unary_expression(&mut self, expression: UnaryExpression) {
        // `~` is a bitwise operator, which Double lacks, see emit_bitwise_expression.
        if expression.operator == UnaryOperator::BitwiseNot {
            self.output.push_str("Double(~");
            self.emit_int32(expression.argument);
            self.output.push(')');
            return;
        }
        // A nested negation is parenthesized by emit_operand, so `- -1` never becomes `--1`,
        // which Kotlin and TypeScript read as a decrement and Swift rejects as `- -1`.
        self.output.push_str(match expression.operator {
            UnaryOperator::Negate => "-",
            UnaryOperator::LogicalNot => "!",
            UnaryOperator::BitwiseNot => unreachable!("emitted above"),
        });
        self.emit_operand(expression.argument);
    }
}

/// The Swift operator on Int32 for a bitwise binary `operator`, or `None` for any other.
fn bitwise_operator(operator: BinaryOperator) -> Option<&'static str> {
    match operator {
        BinaryOperator::BitwiseAnd => Some("&"),
        BinaryOperator::BitwiseOr => Some("|"),
        BinaryOperator::BitwiseXor => Some("^"),
        _ => None,
    }
}

/// Whether Swift 6 rejects `name` as a variable name unless it is in backticks. Checked with
/// `swiftc` by declaring and reading a variable of each name. Swift's reserved words that are
/// also skank keywords, such as `self` and `struct`, are left out, because no skank name can
/// be one.
fn is_reserved(name: &str) -> bool {
    matches!(
        name,
        "_" | "Any"
            | "Self"
            | "as"
            | "associatedtype"
            | "await"
            | "break"
            | "case"
            | "catch"
            | "class"
            | "continue"
            | "default"
            | "defer"
            | "deinit"
            | "do"
            | "else"
            | "enum"
            | "extension"
            | "fallthrough"
            | "false"
            | "fileprivate"
            | "for"
            | "func"
            | "guard"
            | "if"
            | "import"
            | "in"
            | "init"
            | "inout"
            | "internal"
            | "is"
            | "let"
            | "nil"
            | "operator"
            | "precedencegroup"
            | "private"
            | "protocol"
            | "public"
            | "repeat"
            | "rethrows"
            | "return"
            | "static"
            | "subscript"
            | "super"
            | "switch"
            | "throw"
            | "throws"
            | "true"
            | "try"
            | "typealias"
            | "var"
            | "where"
            | "while"
    )
}
