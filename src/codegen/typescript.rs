use crate::analyzer::{Semantic, StructId, Type};
use crate::ast::{
    AssignmentExpression, AssignmentOperator, BinaryExpression, BinaryOperator, CallExpression,
    DoWhileStatement, FunctionDeclaration, IfExpression, MatchExpression, MemberExpression, Node,
    NodeIndex, ReturnStatement, StringInterpolation, StructExpression, Tree, UnaryExpression,
    UnaryOperator, VariableDeclaration, WhileStatement,
};
use crate::keyword::RESERVED_WORD;

use super::{Destination, INDENT};

/// Generates a TypeScript module: every function and struct, followed by a call to `main`. A
/// struct is a class, whose generated `skankCopy` and `skankEquals` methods give it the value
/// semantics of a struct, see [`super::needs_copy`]. It always ends
/// with `export {};`, which makes TypeScript treat it as a module whatever the compiler
/// options. A script would share the global scope with names such as `name` and `length`,
/// which would then be rejected as names.
pub(super) fn generate(tree: &Tree<'_>, semantic: &Semantic) -> String {
    let Node::Program(program) = *tree.node(tree.root) else {
        unreachable!("the root is a program");
    };
    let mut generator = TypeScript {
        tree,
        semantic,
        output: String::with_capacity(tree.source().len()),
        depth: 0,
        receiver: "this",
        in_method: false,
        matches: 0,
    };
    for &declaration in tree.children(program.body) {
        match *tree.node(declaration) {
            Node::FunctionDeclaration(function) => {
                generator.emit_function_declaration(function);
            }
            Node::StructDeclaration(_) => {
                let id = super::declared_struct(tree, semantic, declaration);
                generator.emit_class(id);
            }
            // its methods are emitted in the class of its struct
            Node::ImplDeclaration(_) => continue,
            _ => unreachable!("not a top-level declaration: {declaration:?}"),
        }
        generator.output.push_str("\n\n");
    }
    generator.output.push_str("main();\n");
    generator.output.push_str("export {};\n");
    generator.output
}

struct TypeScript<'a, 'source> {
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
    /// Whether the current node is in a method, where a nested function is emitted as an
    /// arrow function, because a `function` has a `this` of its own, so it could not read
    /// the method's.
    in_method: bool,
}

impl TypeScript<'_, '_> {
    /// Emits a function, without a line break after its closing brace. A function without a
    /// return type gets none, which TypeScript infers as `void`. In a method, it is an arrow
    /// function assigned to a constant, see [`TypeScript::in_method`]. Since a skank function
    /// can only be called after its declaration, it makes no difference that a constant, unlike
    /// a `function`, is not hoisted.
    fn emit_function_declaration(&mut self, declaration: FunctionDeclaration) {
        if self.in_method {
            self.output.push_str("const ");
            self.emit_name(declaration.name);
            self.output.push_str(" = ");
            self.emit_parameters(declaration);
            self.output.push_str(" => ");
            self.emit_block_into(declaration.body, Destination::of_body(declaration), None);
            self.output.push(';');
            return;
        }
        self.output.push_str("function ");
        self.emit_name(declaration.name);
        self.emit_parameters(declaration);
        self.output.push(' ');
        self.emit_block_into(declaration.body, Destination::of_body(declaration), None);
    }

    /// Emits the parameter list of a function, without `self`, followed by its return type.
    fn emit_parameters(&mut self, declaration: FunctionDeclaration) {
        let tree = self.tree;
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
    }

    /// Emits a class with a field for every field of the struct, a constructor that sets them
    /// in declaration order, `skankCopy`, `skankEquals`, and every method.
    fn emit_class(&mut self, id: StructId) {
        let tree = self.tree;
        let semantic = self.semantic;
        let fields = &semantic.struct_info(id).fields;

        self.output.push_str("class ");
        self.emit_struct_name(id);
        self.output.push_str(" {\n");
        self.depth += 1;

        for field in fields {
            self.emit_indent();
            self.emit_member_name(field.name);
            self.output.push_str(": ");
            self.emit_value_type(field.field_type);
            self.output.push_str(";\n");
        }
        if !fields.is_empty() {
            self.output.push('\n');
        }

        // The parameters are named as the fields, but as variables, so a reserved word is
        // renamed, as `emit_name` does.
        self.emit_indent();
        self.output.push_str("constructor(");
        for (position, field) in fields.iter().enumerate() {
            if position > 0 {
                self.output.push_str(", ");
            }
            self.emit_name(field.name);
            self.output.push_str(": ");
            self.emit_value_type(field.field_type);
        }
        if fields.is_empty() {
            self.output.push_str(") {}\n");
        } else {
            self.output.push_str(") {\n");
            self.depth += 1;
            for field in fields {
                self.emit_indent();
                self.output.push_str("this.");
                self.emit_member_name(field.name);
                self.output.push_str(" = ");
                self.emit_name(field.name);
                self.output.push_str(";\n");
            }
            self.depth -= 1;
            self.emit_indent();
            self.output.push_str("}\n");
        }

        // A field that holds a struct is copied and compared by that struct's own methods.
        self.output.push('\n');
        self.emit_indent();
        self.output.push_str("skankCopy(): ");
        self.emit_struct_name(id);
        self.output.push_str(" {\n");
        self.depth += 1;
        self.emit_indent();
        self.output.push_str("return new ");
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
        self.output.push_str(");\n");
        self.depth -= 1;
        self.emit_indent();
        self.output.push_str("}\n\n");

        self.emit_indent();
        self.output.push_str("skankEquals(other: ");
        self.emit_struct_name(id);
        self.output.push_str("): boolean {\n");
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
                self.output.push_str(" === other.");
                self.emit_member_name(field.name);
            }
        }
        self.output.push_str(";\n");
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
    /// is static. One that takes `mut self` and changes it starts by copying `this`.
    fn emit_method(&mut self, declaration: FunctionDeclaration) {
        let receiver = super::receiver(self.tree, declaration);
        if receiver.is_none() {
            self.output.push_str("static ");
        }
        self.emit_member_name(declaration.name);
        self.emit_parameters(declaration);
        self.output.push(' ');

        let copies_self = super::copies_self(self.tree, self.semantic, declaration);
        let saved = (self.receiver, self.in_method);
        self.receiver = if copies_self {
            super::SELF_COPY
        } else {
            "this"
        };
        self.in_method = true;
        let prologue = copies_self.then_some("const skankReceiver = this.skankCopy();");
        self.emit_block_into(
            declaration.body,
            Destination::of_body(declaration),
            prologue,
        );
        (self.receiver, self.in_method) = saved;
    }

    /// Emits the braces of a block whose value is discarded, see
    /// [`TypeScript::emit_block_into`].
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
        self.output.push_str(";\n");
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
            Node::FunctionDeclaration(declaration) => {
                self.emit_function_declaration(declaration);
                self.output.push('\n');
            }
            Node::ExpressionStatement(statement) => {
                self.emit_expression_statement(statement.expression);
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

    /// Emits the expression of an expression statement, through the end of its line. An `if`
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
                _ => {
                    self.emit_assignment_expression(assignment);
                    self.output.push(';');
                }
            },
            _ => {
                self.emit_expression(expression);
                self.output.push(';');
            }
        }
        self.output.push('\n');
    }

    /// Emits a variable declaration, through the end of its line.
    ///
    /// A variable initialized by an `if` or `match` is declared without a value, and each branch of the
    /// `if` after it initializes it, see [`Destination`]. It is a `let` even when it is not
    /// mutable, because a `const` must be declared with its value.
    fn emit_variable_declaration(&mut self, declaration: VariableDeclaration) {
        let init = match *self.tree.node(declaration.init) {
            Node::IfExpression(_) | Node::MatchExpression(_) => Some(declaration.init),
            _ => None,
        };
        self.output
            .push_str(if declaration.mutable || init.is_some() {
                "let "
            } else {
                "const "
            });
        self.emit_name(declaration.binding);
        // Every declaration states its type, even when skank infers it. A `const` without one
        // would take the literal type of a literal initializer, such as `1`, and TypeScript
        // rejects `==` between two literal types that cannot be equal (TS2367), so
        // `let a = 1; let b = 2; let c = a == b;` would not compile.
        let symbol = self.semantic.node_symbol(declaration.binding);
        self.output.push_str(": ");
        self.emit_value_type(self.semantic.symbol_type(symbol));
        let Some(init) = init else {
            self.output.push_str(" = ");
            self.emit_value(declaration.init);
            self.output.push_str(";\n");
            return;
        };
        self.output.push_str(";\n");
        self.emit_indent();
        self.emit_block_like(init, Destination::Initialize(declaration.binding));
        self.output.push('\n');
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
    /// pattern with `===`, as skank's `==` does, rather than with the target's own
    /// matching construct, which may compare differently.
    ///
    /// The discriminant is read where it is when it is a name. Anything else is evaluated once,
    /// into a copy declared before the chain, see [`super::MATCH_SUBJECT`]. The analyzer
    /// requires the arms to cover every value, so the last arm runs whenever no other does: it
    /// is the `else` of the chain, or a plain block when it is the only arm. A name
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
                self.output.push_str("const ");
                self.output.push_str(&name);
                self.output.push_str(": ");
                self.emit_value_type(self.semantic.node_type(expression.discriminant));
                self.output.push_str(" = ");
                self.emit_expression(expression.discriminant);
                self.output.push_str(";\n");
                self.emit_indent();
                name
            }
        };
        let is_bool = self.semantic.node_type(expression.discriminant) == Type::Bool;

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
                    if is_bool {
                        // A boolean constant initialized with a literal is narrowed to that
                        // literal, and TypeScript rejects `===` with the other one (TS2367).
                        self.output.push('(');
                        self.output.push_str(&subject);
                        self.output.push_str(" as boolean)");
                    } else {
                        self.output.push_str(&subject);
                    }
                    self.output.push_str(" === ");
                    self.emit_expression(pattern);
                }
                self.output.push_str(") ");
            }

            let prologue = match *tree.node(patterns[0]) {
                Node::BindingIdentifier => {
                    let start = self.output.len();
                    self.emit_name(patterns[0]);
                    let binding = self.output.split_off(start);
                    let start = self.output.len();
                    self.emit_value_type(self.semantic.node_type(expression.discriminant));
                    let binding_type = self.output.split_off(start);
                    Some(format!("const {binding}: {binding_type} = {subject};"))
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
                self.output.push_str(";\n");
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
        self.output.push_str(";\n");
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
            self.emit_value(statement.argument);
        }
        self.output.push_str(";\n");
    }

    fn emit_assignment_expression(&mut self, expression: AssignmentExpression) {
        self.emit_expression(expression.target);
        self.output.push_str(match expression.operator {
            AssignmentOperator::Assign => " = ",
            AssignmentOperator::AddAssign => " += ",
            AssignmentOperator::SubtractAssign => " -= ",
            AssignmentOperator::MultiplyAssign => " *= ",
            AssignmentOperator::DivideAssign => " /= ",
            AssignmentOperator::RemainderAssign => " %= ",
            // converts both operands as ToInt32, as skank does, see emit_binary_expression
            AssignmentOperator::BitwiseAndAssign => " &= ",
            AssignmentOperator::BitwiseOrAssign => " |= ",
            AssignmentOperator::BitwiseXorAssign => " ^= ",
        });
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

    /// Emits a member access, on a value, or on a class for a static method.
    fn emit_member_expression(&mut self, expression: MemberExpression) {
        self.emit_expression(expression.object);
        self.output.push('.');
        self.emit_member_name(expression.property);
    }

    /// Emits a struct literal as a call to the constructor, whose parameters are in
    /// declaration order, the order the analyzer requires of the fields.
    fn emit_struct_expression(&mut self, expression: StructExpression) {
        let tree = self.tree;
        self.output.push_str("new ");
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

    /// Emits the TypeScript spelling of `value_type`.
    fn emit_value_type(&mut self, value_type: Type) {
        match value_type {
            Type::Float64 => self.output.push_str("number"),
            Type::Bool => self.output.push_str("boolean"),
            Type::String => self.output.push_str("string"),
            Type::Struct(id) => self.emit_struct_name(id),
            Type::Unresolved | Type::Error => {
                unreachable!("codegen runs on error-free trees only")
            }
            Type::Void => unreachable!("no value has the type Void"),
        }
    }

    /// Emits the name of the class of a struct. A name that TypeScript rejects for a class is
    /// prefixed with the word no skank name may contain, as [`TypeScript::emit_name`] does.
    fn emit_struct_name(&mut self, id: StructId) {
        let name = super::struct_name(self.tree, self.semantic, id);
        if is_reserved(name) || is_reserved_class_name(name) {
            self.output.push_str(RESERVED_WORD);
        }
        self.output.push_str(name);
    }

    /// Emits the name of a field or method. A reserved word can name a member, but a class
    /// cannot have a member named `constructor`, which would be its constructor, or a static
    /// one named `prototype`, so these are prefixed as [`TypeScript::emit_name`] does.
    fn emit_member_name(&mut self, node: NodeIndex) {
        let name = self.tree.text(node);
        if matches!(name, "constructor" | "prototype") {
            self.output.push_str(RESERVED_WORD);
        }
        self.output.push_str(name);
    }

    /// Emits the type annotation at `node`.
    fn emit_type(&mut self, node: NodeIndex) {
        if matches!(self.tree.node(node), Node::TypeReference) {
            self.emit_struct_name(super::type_struct(self.semantic, node));
            return;
        }
        self.output.push_str(match *self.tree.node(node) {
            Node::Float64Type => "number",
            Node::BoolType => "boolean",
            Node::StringType => "string",
            Node::Program(_)
            | Node::FunctionDeclaration(_)
            | Node::FormalParameters(_)
            | Node::FormalParameter(_)
            | Node::VariableDeclaration(_)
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
            | Node::AssignmentExpression(_)
            | Node::ParenthesizedExpression(_)
            | Node::CallExpression(_)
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
            | Node::FieldInitializer(_) => unreachable!("not a type: {node:?}"),
        });
    }

    /// Emits the name at `node`. TypeScript has no way to escape a reserved word, so one is
    /// prefixed with the word no skank name may contain, which keeps it from colliding.
    fn emit_name(&mut self, node: NodeIndex) {
        let name = self.tree.text(node);
        if is_reserved(name) {
            self.output.push_str(RESERVED_WORD);
        }
        self.output.push_str(name);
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
            // Every TypeScript number is a double already, so literals are copied as written.
            Node::IntegerLiteral | Node::FloatLiteral => {
                self.output.push_str(self.tree.text(node));
            }
            // spelled the same in every target
            Node::BooleanLiteral => self.output.push_str(self.tree.text(node)),
            // TypeScript has every skank escape, with the same meaning, so a literal is copied
            // as written.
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
        let left_literal = self.literal_type(expression.left);
        match left_literal {
            // TypeScript rejects `===` between two literal types that cannot be equal
            // (TS2367), such as `1 === 2`, so the left operand is widened to its plain type.
            Some(literal_type) if is_equality && self.literal_type(expression.right).is_some() => {
                // `as` binds more tightly than any operator, so an operation is parenthesized.
                self.output.push('(');
                self.emit_operand(expression.left);
                self.output.push_str(" as ");
                self.output.push_str(literal_type);
                self.output.push(')');
            }
            _ => self.emit_operand(expression.left),
        }
        self.output.push_str(match expression.operator {
            BinaryOperator::Add => " + ",
            BinaryOperator::Subtract => " - ",
            BinaryOperator::Multiply => " * ",
            BinaryOperator::Divide => " / ",
            // the remainder with the sign of the dividend, as in Rust
            BinaryOperator::Remainder => " % ",
            // Strict equality never converts its operands, which matches skank, whose
            // operands always have the same type.
            BinaryOperator::Equal => " === ",
            BinaryOperator::NotEqual => " !== ",
            BinaryOperator::LessThan => " < ",
            BinaryOperator::GreaterThan => " > ",
            BinaryOperator::LessThanEqual => " <= ",
            BinaryOperator::GreaterThanEqual => " >= ",
            BinaryOperator::LogicalAnd => " && ",
            BinaryOperator::LogicalOr => " || ",
            // The bitwise operators convert their operands to 32-bit signed integers as the
            // runtime's toInt32 does, which is ECMAScript's ToInt32, so they need no runtime.
            BinaryOperator::BitwiseAnd => " & ",
            BinaryOperator::BitwiseOr => " | ",
            BinaryOperator::BitwiseXor => " ^ ",
        });
        self.emit_operand(expression.right);
    }

    /// Emits a string with interpolations as a template literal. TypeScript converts a number
    /// to text as skank defines it, which is ECMAScript's conversion, so every expression is
    /// interpolated as it is, without the runtime.
    fn emit_string_interpolation(&mut self, interpolation: StringInterpolation) {
        let tree = self.tree;
        self.output.push('`');
        for (position, &part) in tree.children(interpolation.parts).iter().enumerate() {
            // segments are at the even positions, see StringInterpolation::parts
            if position % 2 == 0 {
                self.emit_template_text(tree.text(part));
                continue;
            }
            self.output.push_str("${");
            self.emit_expression(part);
            self.output.push('}');
        }
        self.output.push('`');
    }

    /// Emits the text of a segment, which the lexer has validated, inside a template literal.
    /// A template has every skank escape, but ends at a backtick and reads `${` as the start of
    /// a substitution, so both are escaped.
    fn emit_template_text(&mut self, text: &str) {
        let bytes = text.as_bytes();
        // Text is copied in runs, which only ever end before an ASCII byte, so every run is
        // whole UTF-8 characters.
        let mut run_start = 0;
        let mut index = 0;
        while index < bytes.len() {
            match bytes[index] {
                byte @ (b'`' | b'$') => {
                    self.output.push_str(&text[run_start..index]);
                    self.output.push('\\');
                    self.output.push(byte as char);
                    index += 1;
                    run_start = index;
                }
                // Every escape starts with two bytes that are copied as they are. Skipping both
                // keeps the second backslash of `\\` from escaping what follows it.
                b'\\' => index += 2,
                _ => index += 1,
            }
        }
        self.output.push_str(&text[run_start..]);
    }

    /// The plain type of the expression at `node` when TypeScript may give it a literal type
    /// instead, such as `1` or `true`:
    ///
    /// - A literal, and a negated number literal, have a literal type.
    /// - A Bool variable may have one, although its declaration states `boolean`, because
    ///   `boolean` is the union `true | false`, and TypeScript narrows a variable of a union
    ///   type to the type of the value last assigned to it.
    /// - `!`, `&&` and `||` may have one, depending on their operands: `!true` is `false`, and
    ///   so is `a && false` for any `a`. They are treated as always having one, because a
    ///   needless `as boolean` is harmless.
    ///
    /// A Float64 variable never has a literal type, because its declaration states `number`,
    /// which is no union. A comparison, such as `a < b`, has the plain type `boolean`.
    fn literal_type(&self, node: NodeIndex) -> Option<&'static str> {
        let (node, _) = super::operand(self.tree, node);
        match *self.tree.node(node) {
            Node::IntegerLiteral | Node::FloatLiteral => Some("number"),
            Node::BooleanLiteral => Some("boolean"),
            Node::StringLiteral => Some("string"),
            Node::IdentifierReference => {
                (self.semantic.node_type(node) == Type::Bool).then_some("boolean")
            }
            // A negated number literal is emitted as `-1`, which has the literal type `-1`.
            // A doubly negated one is emitted as `-(-1)`, which is a plain number.
            Node::UnaryExpression(expression) => match expression.operator {
                UnaryOperator::Negate => {
                    let (argument, _) = super::operand(self.tree, expression.argument);
                    matches!(
                        self.tree.node(argument),
                        Node::IntegerLiteral | Node::FloatLiteral
                    )
                    .then_some("number")
                }
                UnaryOperator::LogicalNot => Some("boolean"),
                // `~1` has the plain type `number`, unlike `-1`.
                UnaryOperator::BitwiseNot => None,
            },
            Node::BinaryExpression(expression) => matches!(
                expression.operator,
                BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr
            )
            .then_some("boolean"),
            _ => None,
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
        self.output.push_str(match expression.operator {
            UnaryOperator::Negate => "-",
            UnaryOperator::LogicalNot => "!",
            UnaryOperator::BitwiseNot => "~",
        });
        self.emit_operand(expression.argument);
    }
}

/// Whether a TypeScript module rejects `name` as a variable name. Checked with `tsc --strict`
/// by declaring and reading a variable of each name.
fn is_reserved(name: &str) -> bool {
    matches!(
        name,
        "arguments"
            | "await"
            | "break"
            | "case"
            | "catch"
            | "class"
            | "const"
            | "continue"
            | "debugger"
            | "default"
            | "delete"
            | "do"
            | "else"
            | "enum"
            | "eval"
            | "export"
            | "extends"
            | "false"
            | "finally"
            | "for"
            | "function"
            | "if"
            | "implements"
            | "import"
            | "in"
            | "instanceof"
            | "interface"
            | "let"
            | "new"
            | "null"
            | "package"
            | "private"
            | "protected"
            | "public"
            | "return"
            | "static"
            | "super"
            | "switch"
            | "this"
            | "throw"
            | "true"
            | "try"
            | "typeof"
            | "var"
            | "void"
            | "while"
            | "with"
            | "yield"
    )
}

/// Whether TypeScript rejects `name` as the name of a class, which it does for the names of
/// its primitive types. Checked with `tsc --strict` by declaring a class of each name.
fn is_reserved_class_name(name: &str) -> bool {
    matches!(
        name,
        "any"
            | "bigint"
            | "boolean"
            | "never"
            | "number"
            | "object"
            | "string"
            | "symbol"
            | "undefined"
            | "unknown"
    )
}
