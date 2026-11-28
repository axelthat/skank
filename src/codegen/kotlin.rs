use std::fmt::Write;

use crate::analyzer::{Semantic, StructId, Type};
use crate::ast::{
    AssignmentExpression, AssignmentOperator, BinaryExpression, BinaryOperator, CallExpression,
    DoWhileStatement, FunctionDeclaration, IfExpression, MatchExpression, MemberExpression, Node,
    NodeIndex, ReturnStatement, StringInterpolation, StructExpression, Tree, UnaryExpression,
    UnaryOperator, VariableDeclaration, WhileStatement,
};

use super::{Destination, INDENT};
use crate::keyword::RESERVED_WORD;

/// Generates a Kotlin file of top-level functions and classes. The skank `main` is Kotlin's
/// entrypoint as it is, so nothing calls it. A struct is a class, whose generated `skankCopy`
/// and `skankEquals` methods give it the value semantics of a struct, see
/// [`super::needs_copy`].
pub(super) fn generate(tree: &Tree<'_>, semantic: &Semantic) -> String {
    let Node::Program(program) = *tree.node(tree.root) else {
        unreachable!("the root is a program");
    };
    let mut generator = Kotlin {
        tree,
        semantic,
        output: String::with_capacity(tree.source().len()),
        depth: 0,
        receiver: "this",
        matches: 0,
    };
    let mut first = true;
    for &declaration in tree.children(program.body) {
        if matches!(tree.node(declaration), Node::ImplDeclaration(_)) {
            // its methods are emitted in the class of its struct
            continue;
        }
        if !first {
            generator.output.push('\n');
        }
        first = false;
        match *tree.node(declaration) {
            Node::FunctionDeclaration(function) => {
                generator.emit_function_declaration(function);
            }
            Node::StructDeclaration(_) => {
                let id = super::declared_struct(tree, semantic, declaration);
                generator.emit_class(id);
            }
            _ => unreachable!("not a top-level declaration: {declaration:?}"),
        }
        generator.output.push('\n');
    }
    generator.output
}

struct Kotlin<'a, 'source> {
    tree: &'a Tree<'source>,
    semantic: &'a Semantic,
    output: String,
    /// The number of blocks enclosing the current statement.
    depth: u32,
    /// What `self` is emitted as in the current method: `this`, or the method's copy of it,
    /// see [`super::copies_self`].
    receiver: &'static str,
    /// The number of `match`es that have a copy of their discriminant so far, which numbers
    /// the next one, see [`super::MATCH_SUBJECT`].
    matches: u32,
}

impl Kotlin<'_, '_> {
    /// Emits a class whose primary constructor declares a property for every field, followed
    /// by `skankCopy`, `skankEquals`, every method that takes `self`, and a companion object
    /// with every static method. Each property is a `@JvmField`, a plain field without the
    /// getter and setter a Kotlin property gets, whose names would clash on the JVM with a
    /// method such as `getName` beside a field `name`.
    fn emit_class(&mut self, id: StructId) {
        let tree = self.tree;
        let semantic = self.semantic;
        let fields = &semantic.struct_info(id).fields;

        self.output.push_str("class ");
        self.emit_struct_name(id);
        self.output.push('(');
        for (position, field) in fields.iter().enumerate() {
            if position > 0 {
                self.output.push_str(", ");
            }
            self.output.push_str("@JvmField var ");
            self.emit_member_name(field.name);
            self.output.push_str(": ");
            self.emit_value_type(field.field_type);
        }
        self.output.push_str(") {\n");
        self.depth += 1;

        // A field that holds a struct is copied and compared by that struct's own methods.
        self.emit_indent();
        self.output.push_str("fun skankCopy(): ");
        self.emit_struct_name(id);
        self.output.push_str(" {\n");
        self.depth += 1;
        self.emit_indent();
        self.output.push_str("return ");
        self.emit_struct_name(id);
        self.output.push('(');
        for (position, field) in fields.iter().enumerate() {
            if position > 0 {
                self.output.push_str(", ");
            }
            self.output.push_str("this.");
            self.emit_member_name(field.name);
            if let Type::Struct(_) = field.field_type {
                self.output.push_str(".skankCopy()");
            }
        }
        self.output.push_str(")\n");
        self.depth -= 1;
        self.emit_indent();
        self.output.push_str("}\n\n");

        self.emit_indent();
        self.output.push_str("fun skankEquals(other: ");
        self.emit_struct_name(id);
        self.output.push_str("): Boolean {\n");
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
            self.output.push_str("this.");
            self.emit_member_name(field.name);
            if let Type::Struct(_) = field.field_type {
                self.output.push_str(".skankEquals(other.");
                self.emit_member_name(field.name);
                self.output.push(')');
            } else {
                self.output.push_str(" == other.");
                self.emit_member_name(field.name);
            }
        }
        self.output.push('\n');
        self.depth -= 1;
        self.emit_indent();
        self.output.push_str("}\n");

        let methods = super::methods(tree, semantic, id);
        for &method in methods {
            let declaration = super::function(tree, method);
            if super::receiver(tree, declaration).is_some() {
                self.output.push('\n');
                self.emit_indent();
                self.emit_method(declaration);
                self.output.push('\n');
            }
        }

        let is_static =
            |&&method: &&NodeIndex| super::receiver(tree, super::function(tree, method)).is_none();
        if methods.iter().any(|method| is_static(&method)) {
            self.output.push('\n');
            self.emit_indent();
            self.output.push_str("companion object {\n");
            self.depth += 1;
            for (position, &method) in methods.iter().filter(is_static).enumerate() {
                if position > 0 {
                    self.output.push('\n');
                }
                self.emit_indent();
                self.emit_method(super::function(tree, method));
                self.output.push('\n');
            }
            self.depth -= 1;
            self.emit_indent();
            self.output.push_str("}\n");
        }

        self.depth -= 1;
        self.output.push('}');
    }

    /// Emits a method, without a line break after its closing brace. One that takes `mut self`
    /// and changes it starts by copying `this`.
    fn emit_method(&mut self, declaration: FunctionDeclaration) {
        let copies_self = super::copies_self(self.tree, self.semantic, declaration);
        let saved = self.receiver;
        self.receiver = if copies_self {
            super::SELF_COPY
        } else {
            "this"
        };
        let prologue = copies_self.then_some("val skankReceiver = this.skankCopy()");
        self.emit_function_with(declaration, prologue, Self::emit_member_name);
        self.receiver = saved;
    }
    /// Emits a function, without a line break after its closing brace.
    fn emit_function_declaration(&mut self, declaration: FunctionDeclaration) {
        self.emit_function_with(declaration, None, Self::emit_name);
    }

    /// Emits a function whose name is emitted by `emit_name`, and whose body starts with the
    /// `prologue` line, if any, see [`Kotlin::emit_block`].
    fn emit_function_with(
        &mut self,
        declaration: FunctionDeclaration,
        prologue: Option<&str>,
        emit_name: fn(&mut Self, NodeIndex),
    ) {
        let tree = self.tree;
        self.output.push_str("fun ");
        emit_name(self, declaration.name);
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
            self.emit_name(formal.binding);
            self.output.push_str(": ");
            self.emit_type(formal.type_annotation);
        }
        self.output.push(')');
        if !declaration.return_type.is_null() {
            self.output.push_str(": ");
            self.emit_type(declaration.return_type);
        }
        self.output.push(' ');
        self.emit_block_into(
            declaration.body,
            Destination::of_body(declaration),
            prologue,
        );
    }

    /// Emits the braces of a block whose value is discarded, see [`Kotlin::emit_block_into`].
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
                self.emit_value(tail);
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
                self.emit_value(tail);
            }
        }
        self.output.push('\n');
    }

    fn emit_indent(&mut self) {
        for _ in 0..self.depth {
            self.output.push_str(INDENT);
        }
    }

    /// Emits a statement on a line of its own.
    fn emit_statement(&mut self, node: NodeIndex) {
        self.emit_indent();
        match *self.tree.node(node) {
            Node::VariableDeclaration(declaration) => self.emit_variable_declaration(declaration),
            Node::FunctionDeclaration(declaration) => self.emit_function_declaration(declaration),
            Node::ExpressionStatement(statement) => {
                self.emit_expression_statement(statement.expression);
            }
            Node::ReturnStatement(statement) => self.emit_return_statement(statement),
            Node::WhileStatement(_) | Node::DoWhileStatement(_) => self.emit_loop(node),
            Node::LabeledStatement(statement) => {
                self.emit_name(statement.label);
                self.output.push_str("@ ");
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
        self.output.push('\n');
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

    /// Emits a variable declaration, without a line break after it.
    ///
    /// A variable initialized by an `if` or `match` is declared without a value, with its type, and each
    /// branch of the `if` after it initializes it, see [`Destination`]. Kotlin accepts this for
    /// a `val` too, as each path initializes it once.
    fn emit_variable_declaration(&mut self, declaration: VariableDeclaration) {
        self.output
            .push_str(if declaration.mutable { "var " } else { "val " });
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
            self.emit_value(declaration.init);
            return;
        }
        let symbol = self.semantic.node_symbol(declaration.binding);
        self.output.push_str(": ");
        self.emit_value_type(self.semantic.symbol_type(symbol));
        self.output.push('\n');
        self.emit_indent();
        self.emit_block_like(
            declaration.init,
            Destination::Initialize(declaration.binding),
        );
    }

    /// Emits an `if`, without a line break after its last brace, sending the value of each
    /// branch to `destination`.
    fn emit_if(&mut self, expression: IfExpression, destination: Destination) {
        self.output.push_str("if (");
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
    /// pattern with `==`, which compares two Doubles as
    /// IEEE 754 does when both are typed as Double, as skank's `==` does, rather than with the target's own
    /// matching construct, which may compare differently.
    ///
    /// The discriminant is read where it is when it is a name. Anything else is evaluated once,
    /// into a copy declared before the chain, see [`super::MATCH_SUBJECT`]. The analyzer
    /// requires the arms to cover every value, so the last arm runs whenever no other does: it
    /// is the `else` of the chain, or a `run` block, whose lambda is inlined, so a `return`, `break` or
    /// `continue` in it acts on the code around it, when it is the only arm. A name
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
                self.output.push_str("val ");
                self.output.push_str(&name);
                self.output.push_str(" = ");
                self.emit_expression(expression.discriminant);
                self.output.push('\n');
                self.emit_indent();
                name
            }
        };

        let arms = tree.children(expression.arms);
        for (position, &arm) in arms.iter().enumerate() {
            let arm = super::match_arm(tree, arm);
            let patterns = tree.children(arm.patterns);
            if position > 0 {
                self.output.push_str(" else ");
            }
            if position + 1 < arms.len() {
                self.output.push_str("if (");
                for (index, &pattern) in patterns.iter().enumerate() {
                    if index > 0 {
                        self.output.push_str(" || ");
                    }
                    self.output.push_str(&subject);
                    self.output.push_str(" == ");
                    self.emit_expression(pattern);
                }
                self.output.push_str(") ");
            } else if position == 0 {
                self.output.push_str("run ");
            }

            let prologue = match *tree.node(patterns[0]) {
                Node::BindingIdentifier => {
                    let start = self.output.len();
                    self.emit_name(patterns[0]);
                    let binding = self.output.split_off(start);
                    Some(format!("val {binding} = {subject}"))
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

    fn emit_loop(&mut self, node: NodeIndex) {
        match *self.tree.node(node) {
            Node::WhileStatement(statement) => self.emit_while_statement(statement),
            Node::DoWhileStatement(statement) => self.emit_do_while_statement(statement),
            _ => unreachable!("not a loop: {node:?}"),
        }
    }

    /// Emits a `break` or `continue`, named by `keyword`, with its `label`, if any, after an
    /// `@`, as in `break@outer`.
    fn emit_jump(&mut self, keyword: &str, label: NodeIndex) {
        self.output.push_str(keyword);
        if !label.is_null() {
            self.output.push('@');
            self.emit_name(label);
        }
    }

    fn emit_while_statement(&mut self, statement: WhileStatement) {
        self.output.push_str("while (");
        self.emit_expression(statement.test);
        self.output.push_str(") ");
        self.emit_block(statement.body, None);
    }

    fn emit_do_while_statement(&mut self, statement: DoWhileStatement) {
        self.output.push_str("do ");
        self.emit_block(statement.body, None);
        self.output.push_str(" while (");
        self.emit_expression(statement.test);
        self.output.push(')');
    }

    /// Emits a `return`, without a line break after it. One that returns the value of an `if`
    /// or `match` returns in each branch, see [`Destination`].
    fn emit_return_statement(&mut self, statement: ReturnStatement) {
        if !statement.argument.is_null()
            && matches!(
                self.tree.node(statement.argument),
                Node::IfExpression(_) | Node::MatchExpression(_)
            )
        {
            self.emit_block_like(statement.argument, Destination::Return);
            return;
        }
        self.output.push_str("return");
        if !statement.argument.is_null() {
            self.output.push(' ');
            self.emit_value(statement.argument);
        }
    }

    fn emit_assignment_expression(&mut self, expression: AssignmentExpression) {
        self.emit_expression(expression.target);
        let operator = match expression.operator {
            AssignmentOperator::Assign => " = ",
            AssignmentOperator::AddAssign => " += ",
            AssignmentOperator::SubtractAssign => " -= ",
            AssignmentOperator::MultiplyAssign => " *= ",
            AssignmentOperator::DivideAssign => " /= ",
            AssignmentOperator::RemainderAssign => " %= ",
            // Double has no bitwise operations, so the operation is assigned instead. The target
            // is a name or a field, which reads the same when emitted twice.
            AssignmentOperator::BitwiseAndAssign => {
                return self.emit_bitwise_assignment(expression, "and");
            }
            AssignmentOperator::BitwiseOrAssign => {
                return self.emit_bitwise_assignment(expression, "or");
            }
            AssignmentOperator::BitwiseXorAssign => {
                return self.emit_bitwise_assignment(expression, "xor");
            }
        };
        self.output.push_str(operator);
        self.emit_value(expression.value);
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
            self.emit_value(argument);
        }
        self.output.push(')');
    }

    /// Emits a member access, on a value, or on a class for a static method of its companion
    /// object.
    fn emit_member_expression(&mut self, expression: MemberExpression) {
        self.emit_expression(expression.object);
        self.output.push('.');
        self.emit_member_name(expression.property);
    }

    /// Emits a struct literal as a call to the primary constructor, whose parameters are in
    /// declaration order, the order the analyzer requires of the fields.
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
            self.emit_value(field.value);
        }
        self.output.push(')');
    }

    /// Emits the expression at `node`, which is used as a value, followed by a call to
    /// `skankCopy` when it is a struct that something else holds, see [`super::needs_copy`].
    fn emit_value(&mut self, node: NodeIndex) {
        self.emit_expression(node);
        if super::needs_copy(self.tree, self.semantic, node) {
            self.output.push_str(".skankCopy()");
        }
    }

    /// Emits the Kotlin spelling of `value_type`.
    fn emit_value_type(&mut self, value_type: Type) {
        match value_type {
            Type::Float64 => self.output.push_str("Double"),
            Type::Bool => self.output.push_str("Boolean"),
            Type::String => self.output.push_str("String"),
            Type::Struct(id) => self.emit_struct_name(id),
            Type::Unresolved | Type::Error => {
                unreachable!("codegen runs on error-free trees only")
            }
            Type::Void => unreachable!("no value has the type Void"),
        }
    }

    /// Emits the name of the class of a struct. A name that Kotlin reserves, or that would
    /// hide a class the generated code uses, is prefixed with the word no skank name may
    /// contain, which keeps it from colliding.
    fn emit_struct_name(&mut self, id: StructId) {
        let name = super::struct_name(self.tree, self.semantic, id);
        if is_reserved(name) || is_reserved_class_name(name) {
            self.output.push_str(RESERVED_WORD);
        }
        self.output.push_str(name);
    }

    /// Emits the name of a field or method, in backticks when Kotlin reserves it. A name that
    /// would clash with a member every class inherits, or with the companion object, is
    /// prefixed instead, as [`Kotlin::emit_struct_name`] does.
    fn emit_member_name(&mut self, node: NodeIndex) {
        let name = self.tree.text(node);
        if is_reserved_member_name(name) {
            self.output.push_str(RESERVED_WORD);
            self.output.push_str(name);
        } else {
            self.emit_name(node);
        }
    }

    /// Emits the name at `node`, in backticks when Kotlin reserves it.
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
            Node::BoolType => self.output.push_str("Boolean"),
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
            // Kotlin types `1` as an Int and never converts it to a Double, so an integer
            // literal gets a fractional part.
            Node::IntegerLiteral => {
                self.output.push_str(self.tree.text(node));
                self.output.push_str(".0");
            }
            Node::FloatLiteral => self.output.push_str(self.tree.text(node)),
            // spelled the same in every target
            Node::BooleanLiteral => self.output.push_str(self.tree.text(node)),
            Node::StringLiteral => self.emit_string_literal(node),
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

    /// Emits a string literal, which Kotlin writes the same way, apart from its text, see
    /// [`Kotlin::emit_string_text`].
    fn emit_string_literal(&mut self, node: NodeIndex) {
        let text = self.tree.text(node);
        self.output.push('"');
        self.emit_string_text(&text[1..text.len() - 1]);
        self.output.push('"');
    }

    /// Emits a string with interpolations as a Kotlin string template. Kotlin converts a Double
    /// to text differently from skank, such as `3.0` for `3`, so a Float64 is converted by the
    /// runtime's `formatNumber`, named in full so that it needs no import. Bool and String are
    /// converted the same way in every target.
    fn emit_string_interpolation(&mut self, interpolation: StringInterpolation) {
        let tree = self.tree;
        self.output.push('"');
        for (position, &part) in tree.children(interpolation.parts).iter().enumerate() {
            // segments are at the even positions, see StringInterpolation::parts
            if position % 2 == 0 {
                self.emit_string_text(tree.text(part));
                continue;
            }
            self.output.push_str("${");
            if self.semantic.node_type(part) == Type::Float64 {
                self.output.push_str("skank.formatNumber(");
                self.emit_expression(part);
                self.output.push(')');
            } else {
                self.emit_expression(part);
            }
            self.output.push('}');
        }
        self.output.push('"');
    }

    /// Emits the text of a string literal or segment, without quotes, which the lexer has
    /// validated. Kotlin has the skank escapes but `\u{...}`, and reads `$` as the start of a
    /// string template.
    fn emit_string_text(&mut self, text: &str) {
        let bytes = text.as_bytes();
        // Text is copied in runs, which only ever end before an ASCII byte, so every run is
        // whole UTF-8 characters.
        let mut run_start = 0;
        let mut index = 0;
        while index < bytes.len() {
            match bytes[index] {
                b'$' => {
                    self.output.push_str(&text[run_start..index]);
                    self.output.push_str("\\$");
                    index += 1;
                    run_start = index;
                }
                b'\\' if bytes[index + 1] == b'u' => {
                    self.output.push_str(&text[run_start..index]);
                    // past the `\u{`
                    let digits_start = index + 3;
                    let digits_end = digits_start + text[digits_start..].find('}').unwrap();
                    let digits = &text[digits_start..digits_end];
                    let value = u32::from_str_radix(digits, 16).unwrap();
                    let character = char::from_u32(value).unwrap();
                    // Kotlin's `\u` takes four digits, one UTF-16 unit, so a character past
                    // `FFFF` is spelled as its surrogate pair.
                    let mut units = [0; 2];
                    for unit in character.encode_utf16(&mut units) {
                        let _ = write!(self.output, "\\u{unit:04X}");
                    }
                    index = digits_end + 1;
                    run_start = index;
                }
                // Every other escape is two bytes and spelled the same in Kotlin. Skipping both
                // keeps the second backslash of `\\` from starting another escape.
                b'\\' => index += 2,
                _ => index += 1,
            }
        }
        self.output.push_str(&text[run_start..]);
    }

    /// Emits a binary operation. Two structs are equal when their fields are, which their
    /// class's `skankEquals` tells.
    fn emit_binary_expression(&mut self, expression: BinaryExpression) {
        let is_equality = matches!(
            expression.operator,
            BinaryOperator::Equal | BinaryOperator::NotEqual
        );
        if is_equality && let Type::Struct(_) = self.semantic.node_type(expression.left) {
            if expression.operator == BinaryOperator::NotEqual {
                self.output.push('!');
            }
            self.emit_operand(expression.left);
            self.output.push_str(".skankEquals(");
            self.emit_expression(expression.right);
            self.output.push(')');
            return;
        }
        if let Some(function) = bitwise_function(expression.operator) {
            self.emit_bitwise_expression(expression.left, function, expression.right);
            return;
        }
        self.emit_operand(expression.left);
        self.output.push_str(match expression.operator {
            BinaryOperator::Add => " + ",
            BinaryOperator::Subtract => " - ",
            BinaryOperator::Multiply => " * ",
            BinaryOperator::Divide => " / ",
            // the remainder with the sign of the dividend, as in Rust
            BinaryOperator::Remainder => " % ",
            BinaryOperator::Equal => " == ",
            BinaryOperator::NotEqual => " != ",
            BinaryOperator::LessThan => " < ",
            BinaryOperator::GreaterThan => " > ",
            BinaryOperator::LessThanEqual => " <= ",
            BinaryOperator::GreaterThanEqual => " >= ",
            BinaryOperator::LogicalAnd => " && ",
            BinaryOperator::LogicalOr => " || ",
            BinaryOperator::BitwiseAnd | BinaryOperator::BitwiseOr | BinaryOperator::BitwiseXor => {
                unreachable!("emitted above")
            }
        });
        self.emit_operand(expression.right);
    }

    /// Emits the rest of `target = target.function(value)`, after the target, for a compound
    /// bitwise assignment, see [`Kotlin::emit_bitwise_expression`].
    fn emit_bitwise_assignment(&mut self, expression: AssignmentExpression, function: &str) {
        self.output.push_str(" = ");
        self.emit_bitwise_expression(expression.target, function, expression.value);
    }

    /// Emits `left.function(right)` for a bitwise infix `function` of Kotlin's Int, `and`,
    /// `or` or `xor`. Double has none, so the operation is on Int operands, see
    /// [`Kotlin::emit_int32`], and its result is converted back to Double.
    fn emit_bitwise_expression(&mut self, left: NodeIndex, function: &str, right: NodeIndex) {
        self.emit_int32_operation(left, function, right);
        self.output.push_str(".toDouble()");
    }

    fn emit_int32_operation(&mut self, left: NodeIndex, function: &str, right: NodeIndex) {
        self.emit_int32(left);
        self.output.push('.');
        self.output.push_str(function);
        self.output.push('(');
        self.emit_int32(right);
        self.output.push(')');
    }

    /// Emits the Float64 at `node` as an Int, converted by the runtime's `toInt32`, named in
    /// full so that it needs no import, which wraps it as ECMAScript does where Kotlin's `toInt`
    /// would clamp it. A bitwise operation is emitted on Int operands as it is instead, since
    /// converting its Int result to Double and back would give the same Int. It is a chain of
    /// calls, which needs no parentheses as the receiver of another.
    fn emit_int32(&mut self, node: NodeIndex) {
        let (node, _) = super::operand(self.tree, node);
        match *self.tree.node(node) {
            Node::BinaryExpression(expression)
                if let Some(function) = bitwise_function(expression.operator) =>
            {
                self.emit_int32_operation(expression.left, function, expression.right);
            }
            Node::UnaryExpression(expression)
                if expression.operator == UnaryOperator::BitwiseNot =>
            {
                self.emit_int32(expression.argument);
                self.output.push_str(".inv()");
            }
            _ => {
                self.output.push_str("skank.toInt32(");
                self.emit_expression(node);
                self.output.push(')');
            }
        }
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

    fn emit_unary_expression(&mut self, expression: UnaryExpression) {
        // A nested negation is parenthesized by emit_operand, so `- -1` never becomes `--1`,
        // which Kotlin and TypeScript read as a decrement and Swift rejects as `- -1`.
        if expression.operator == UnaryOperator::BitwiseNot {
            // see emit_bitwise_expression
            self.emit_int32(expression.argument);
            self.output.push_str(".inv().toDouble()");
            return;
        }
        self.output.push_str(match expression.operator {
            UnaryOperator::Negate => "-",
            UnaryOperator::LogicalNot => "!",
            UnaryOperator::BitwiseNot => unreachable!("emitted above"),
        });
        self.emit_operand(expression.argument);
    }
}

/// The infix function of Kotlin's Int for a bitwise binary `operator`, or `None` for any other.
fn bitwise_function(operator: BinaryOperator) -> Option<&'static str> {
    match operator {
        BinaryOperator::BitwiseAnd => Some("and"),
        BinaryOperator::BitwiseOr => Some("or"),
        BinaryOperator::BitwiseXor => Some("xor"),
        _ => None,
    }
}

/// Whether Kotlin rejects `name` as a variable name unless it is in backticks. Checked with
/// `kotlinc` by declaring and reading a variable of each name.
fn is_reserved(name: &str) -> bool {
    // Kotlin reserves every name made only of underscores, such as `_` and `__`.
    if name.bytes().all(|byte| byte == b'_') {
        return true;
    }
    matches!(
        name,
        "as" | "break"
            | "class"
            | "continue"
            | "do"
            | "else"
            | "false"
            | "for"
            | "fun"
            | "if"
            | "in"
            | "interface"
            | "is"
            | "null"
            | "object"
            | "package"
            | "return"
            | "super"
            | "this"
            | "throw"
            | "true"
            | "try"
            | "typealias"
            | "typeof"
            | "val"
            | "var"
            | "when"
            | "while"
    )
}

/// Whether a class named `name` would hide a class the generated code uses, or clash with a
/// name Kotlin generates. Checked with `kotlinc` by declaring a class of each name.
fn is_reserved_class_name(name: &str) -> bool {
    matches!(
        name,
        "Boolean" | "Companion" | "Double" | "JvmField" | "MainKt" | "Suppress"
    )
}

/// Whether a member named `name` would clash with a member every class inherits from `Any`
/// or the JVM's `Object`, or, for a field, with the companion object. Checked with `kotlinc`
/// by declaring a member of each name.
fn is_reserved_member_name(name: &str) -> bool {
    matches!(
        name,
        "Companion" | "hashCode" | "notify" | "notifyAll" | "toString" | "wait"
    )
}
