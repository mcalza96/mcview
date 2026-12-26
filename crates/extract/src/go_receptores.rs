//! Tipos de receptor en Go: qué tipo tiene `x` en `x.M()`.
//!
//! Recorre el árbol una vez, de arriba abajo, con los ámbitos de bloque de
//! Go, y deja tres hechos: los campos de cada `struct`, el tipo que devuelve
//! cada función (y el declarado de cada variable de paquete) y la cadena de
//! tipos de cada receptor que se puede leer. No resuelve nada.

use crate::children_of;
use crate::receptor::{self, Ambitos, Cadena, Ligadura, ABIERTO, BASE, ELEMENTO};
use mcview_facts::{DeclField, DeferredReceiver, FnReturn, ImportBinding};
use std::collections::BTreeMap;
use tree_sitter::Node;

#[derive(Default)]
pub(crate) struct TiposGo {
    pub decl_fields: Vec<DeclField>,
    pub fn_returns: Vec<FnReturn>,
    pub deferred_receivers: Vec<DeferredReceiver>,
}

/// Anidamiento máximo que se sigue dentro de una expresión.
const HONDO: u8 = 16;
/// Receptores más largos que esto viajan sin su texto.
const TEXTO_CORTO: usize = 48;

struct Pase<'a> {
    src: &'a str,
    imports: &'a BTreeMap<String, ImportBinding>,
    ambitos: Ambitos,
    /// Parámetros de tipo de las declaraciones abiertas.
    params_tipo: Vec<Vec<&'a str>>,
    /// Alias de cada `switch x := y.(type)` abierto.
    alias_switch: Vec<Option<&'a str>>,
    out: TiposGo,
}

pub(crate) fn tipos_go<'a>(
    raiz: Node<'a>,
    src: &'a str,
    imports: &'a BTreeMap<String, ImportBinding>,
) -> TiposGo {
    let mut p = Pase {
        src,
        imports,
        ambitos: Ambitos::default(),
        params_tipo: Vec::new(),
        alias_switch: Vec::new(),
        out: TiposGo::default(),
    };
    let mut cursor = raiz.walk();
    'pase: loop {
        p.entrar(cursor.node());
        if cursor.goto_first_child() {
            continue;
        }
        loop {
            p.salir(cursor.node());
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                break 'pase;
            }
        }
    }
    p.out
}

fn linea(n: Node) -> u32 {
    n.start_position().row as u32 + 1
}

fn es_declaracion(kind: &str) -> bool {
    matches!(
        kind,
        "function_declaration" | "method_declaration" | "func_literal"
    )
}

fn abre_ambito(kind: &str) -> bool {
    es_declaracion(kind)
        || matches!(
            kind,
            "block"
                | "if_statement"
                | "for_statement"
                | "expression_switch_statement"
                | "type_switch_statement"
                | "select_statement"
                | "expression_case"
                | "type_case"
                | "default_case"
                | "communication_case"
        )
}

impl<'a> Pase<'a> {
    fn texto(&self, n: Node) -> &'a str {
        &self.src[n.start_byte()..n.end_byte()]
    }

    fn entrar(&mut self, n: Node<'a>) {
        let kind = n.kind();
        if abre_ambito(kind) {
            self.ambitos.abrir();
        }
        match kind {
            "function_declaration" | "method_declaration" => {
                let nombres = self.params_de_tipo(n);
                self.params_tipo.push(nombres);
                self.anotar_retorno(n);
            }
            "type_spec" | "type_alias" => {
                let nombres = self.params_de_tipo(n);
                self.params_tipo.push(nombres);
                self.anotar_tipo(n);
            }
            "type_switch_statement" => {
                let alias = n
                    .child_by_field_name("alias")
                    .and_then(|a| a.named_child(0))
                    .map(|a| self.texto(a));
                self.alias_switch.push(alias);
            }
            "type_case" => self.ligar_caso(n),
            "selector_expression" => self.anotar_receptor(n),
            _ => {}
        }
    }

    /// Una declaración liga al salir: su lado derecho todavía ve la
    /// variable anterior del mismo nombre.
    fn salir(&mut self, n: Node<'a>) {
        let kind = n.kind();
        match kind {
            "function_declaration" | "method_declaration" | "type_spec" | "type_alias" => {
                self.params_tipo.pop();
            }
            "type_switch_statement" => {
                self.alias_switch.pop();
            }
            "parameter_list" if n.parent().is_some_and(|p| es_declaracion(p.kind())) => {
                self.ligar_parametros(n)
            }
            "var_spec" => self.ligar_var(n),
            "short_var_declaration" | "receive_statement" => {
                self.ligar_lados(n, false);
            }
            "range_clause" => self.ligar_lados(n, true),
            _ => {}
        }
        if abre_ambito(kind) {
            self.ambitos.cerrar();
        }
    }

    /// `func F[T any]`, `type L[T any]` y el `T` de `func (l *L[T])`.
    fn params_de_tipo(&self, n: Node<'a>) -> Vec<&'a str> {
        let mut out = Vec::new();
        if let Some(tp) = n.child_by_field_name("type_parameters") {
            for d in children_of(tp) {
                if d.kind() == "type_parameter_declaration" {
                    out.extend(
                        children_of(d)
                            .into_iter()
                            .filter(|c| c.kind() == "identifier")
                            .map(|c| self.texto(c)),
                    );
                }
            }
        }
        if let Some(r) = n.child_by_field_name("receiver") {
            for x in crate::walk_nodes(r) {
                if x.kind() == "type_arguments" {
                    out.extend(
                        crate::walk_nodes(x)
                            .into_iter()
                            .filter(|c| c.kind() == "type_identifier")
                            .map(|c| self.texto(c)),
                    );
                }
            }
        }
        out
    }

    /// El tipo escrito, o `None` si no nombra uno (predeclarado, parámetro
    /// de tipo, función, `struct` anónimo).
    fn tipo(&self, n: Node<'a>) -> Option<String> {
        let mut n = n;
        let mut marcas = 0;
        loop {
            match n.kind() {
                "pointer_type" | "parenthesized_type" => n = n.named_child(0)?,
                "generic_type" => n = n.child_by_field_name("type")?,
                "slice_type" | "array_type" | "implicit_length_array_type" => {
                    marcas += 1;
                    n = n.child_by_field_name("element")?;
                }
                "map_type" | "channel_type" => {
                    marcas += 1;
                    n = n.child_by_field_name("value")?;
                }
                "type_identifier" => {
                    let t = self.texto(n);
                    if crate::go_extract::es_predeclarado_go(t)
                        || self.params_tipo.iter().any(|ps| ps.contains(&t))
                    {
                        return None;
                    }
                    return Some(ELEMENTO.repeat(marcas) + t);
                }
                "qualified_type" => {
                    let paquete = self.texto(n.child_by_field_name("package")?);
                    let nombre = self.texto(n.child_by_field_name("name")?);
                    let spec = &self.imports.get(paquete)?.spec;
                    return Some(format!("{}{spec}::{nombre}", ELEMENTO.repeat(marcas)));
                }
                _ => return None,
            }
        }
    }

    /// De qué tipo queda una expresión.
    fn expresion(&self, n: Node<'a>, hondo: u8) -> Option<Cadena> {
        if hondo == 0 {
            return None;
        }
        match n.kind() {
            "parenthesized_expression" => self.expresion(n.named_child(0)?, hondo - 1),
            "unary_expression" => {
                let dentro = self.expresion(n.child_by_field_name("operand")?, hondo - 1)?;
                match n.child_by_field_name("operator")?.kind() {
                    "&" | "*" => Some(dentro),
                    "<-" => receptor::elemento(dentro),
                    _ => None,
                }
            }
            "composite_literal" => {
                Some(receptor::raiz(&self.tipo(n.child_by_field_name("type")?)?))
            }
            "type_assertion_expression" => {
                Some(receptor::raiz(&self.tipo(n.child_by_field_name("type")?)?))
            }
            "type_conversion_expression" => {
                Some(receptor::raiz(&self.tipo(n.child_by_field_name("type")?)?))
            }
            "index_expression" => {
                receptor::elemento(self.expresion(n.child_by_field_name("operand")?, hondo - 1)?)
            }
            "slice_expression" => self.expresion(n.child_by_field_name("operand")?, hondo - 1),
            "identifier" => {
                let nombre = self.texto(n);
                match self.ambitos.de(nombre) {
                    Ligadura::Conocida(c) => Some(c.clone()),
                    Ligadura::Desconocida => None,
                    Ligadura::Libre => (!crate::go_extract::es_predeclarado_go(nombre)
                        && !self.imports.contains_key(nombre))
                    .then(|| receptor::libre(nombre, "")),
                }
            }
            "selector_expression" => {
                let operando = n.child_by_field_name("operand")?;
                let nombre = self.texto(n.child_by_field_name("field")?);
                match self.paquete(operando) {
                    Some(spec) => Some(receptor::libre(nombre, spec)),
                    None => receptor::campo(self.expresion(operando, hondo - 1)?, nombre),
                }
            }
            "call_expression" => self.llamada(n, hondo),
            _ => None,
        }
    }

    fn llamada(&self, n: Node<'a>, hondo: u8) -> Option<Cadena> {
        let funcion = n.child_by_field_name("function")?;
        match funcion.kind() {
            "identifier" => {
                let nombre = self.texto(funcion);
                if !matches!(self.ambitos.de(nombre), Ligadura::Libre) {
                    return None;
                }
                let arg = || {
                    n.child_by_field_name("arguments")
                        .and_then(|a| a.named_child(0))
                };
                match nombre {
                    "new" | "make" => Some(receptor::raiz(&self.tipo(arg()?)?)),
                    "append" => self.expresion(arg()?, hondo - 1),
                    _ if crate::go_extract::es_predeclarado_go(nombre) => None,
                    _ => Some(receptor::libre(nombre, "")),
                }
            }
            "selector_expression" => {
                let operando = funcion.child_by_field_name("operand")?;
                let nombre = self.texto(funcion.child_by_field_name("field")?);
                match self.paquete(operando) {
                    Some(spec) => Some(receptor::libre(nombre, spec)),
                    None => receptor::retorno(self.expresion(operando, hondo - 1)?, nombre),
                }
            }
            _ => None,
        }
    }

    /// El import que nombra un operando, si ninguna variable lo tapa.
    fn paquete(&self, n: Node) -> Option<&'a str> {
        if n.kind() != "identifier" {
            return None;
        }
        let nombre = self.texto(n);
        let import = self.imports.get(nombre)?;
        matches!(self.ambitos.de(nombre), Ligadura::Libre).then_some(import.spec.as_str())
    }

    fn ligar_parametros(&mut self, lista: Node<'a>) {
        for d in children_of(lista) {
            let varios = match d.kind() {
                "parameter_declaration" => "",
                "variadic_parameter_declaration" => ELEMENTO,
                _ => continue,
            };
            let tipo = d
                .child_by_field_name("type")
                .and_then(|t| self.tipo(t))
                .map(|t| receptor::raiz(&format!("{varios}{t}")));
            for c in children_of(d) {
                if c.kind() == "identifier" {
                    self.ambitos.ligar(self.texto(c), tipo.clone());
                }
            }
        }
    }

    fn ligar_var(&mut self, n: Node<'a>) {
        let nombres: Vec<Node> = children_of(n)
            .into_iter()
            .filter(|c| c.kind() == "identifier")
            .collect();
        let tipos: Vec<Option<Cadena>> = match n.child_by_field_name("type") {
            Some(t) => vec![self.tipo(t).map(|t| receptor::raiz(&t)); nombres.len()],
            None => self.valores(n.child_by_field_name("value"), nombres.len()),
        };
        let de_paquete = n
            .parent()
            .map(|p| if p.kind() == "var_spec_list" { p.parent() } else { Some(p) })
            .and_then(|p| p?.parent())
            .is_some_and(|p| p.kind() == "source_file");
        for (nombre, tipo) in nombres.into_iter().zip(tipos) {
            let texto = self.texto(nombre);
            if !de_paquete {
                self.ambitos.ligar(texto, tipo);
            } else if let Some([mcview_facts::ReceiverStep::Root { name, path }]) =
                tipo.as_deref()
            {
                self.out.fn_returns.push(FnReturn {
                    line: linea(nombre),
                    name: texto.to_owned(),
                    type_name: name.clone(),
                    type_path: path.clone(),
                    ..FnReturn::default()
                });
            }
        }
    }

    /// Tipos del lado derecho para `cuantos` nombres. Con una sola
    /// expresión y varios nombres solo se conoce el primero (`v, err :=`).
    fn valores(&self, lista: Option<Node<'a>>, cuantos: usize) -> Vec<Option<Cadena>> {
        let Some(lista) = lista else {
            return vec![None; cuantos];
        };
        let nodos: Vec<Node> = if lista.kind() == "expression_list" {
            children_of(lista).into_iter().filter(|c| c.is_named()).collect()
        } else {
            vec![lista]
        };
        let mut out = vec![None; cuantos];
        if nodos.len() == cuantos || nodos.len() == 1 {
            for (hueco, nodo) in out.iter_mut().zip(nodos) {
                *hueco = self.expresion(nodo, HONDO);
            }
        }
        out
    }

    fn ligar_lados(&mut self, n: Node<'a>, recorrido: bool) {
        let Some(izq) = n.child_by_field_name("left") else {
            return;
        };
        // `x = <-ch` y `for x = range` asignan, no declaran.
        if n.kind() != "short_var_declaration"
            && !children_of(n).into_iter().any(|c| c.kind() == ":=")
        {
            return;
        }
        let nombres: Vec<Node> = children_of(izq).into_iter().filter(|c| c.is_named()).collect();
        let mut tipos = self.valores(n.child_by_field_name("right"), nombres.len());
        if recorrido {
            // `for i, v := range xs`: el segundo nombre es el elemento.
            let elemento = tipos
                .first_mut()
                .and_then(Option::take)
                .and_then(receptor::elemento);
            tipos = vec![None; nombres.len()];
            if let Some(hueco) = tipos.get_mut(1) {
                *hueco = elemento;
            }
        }
        for (nombre, tipo) in nombres.into_iter().zip(tipos) {
            if nombre.kind() == "identifier" {
                self.ambitos.ligar(self.texto(nombre), tipo);
            }
        }
    }

    /// `case *T:` da su tipo al alias del `switch`; con varios tipos no.
    fn ligar_caso(&mut self, n: Node<'a>) {
        let Some(Some(alias)) = self.alias_switch.last().copied() else {
            return;
        };
        let mut cursor = n.walk();
        let tipos: Vec<Node> = n
            .children_by_field_name("type", &mut cursor)
            .filter(|c| c.is_named())
            .collect();
        let tipo = match tipos.as_slice() {
            [t] => self.tipo(*t).map(|t| receptor::raiz(&t)),
            _ => None,
        };
        self.ambitos.ligar(alias, tipo);
    }

    fn anotar_retorno(&mut self, n: Node<'a>) {
        let (Some(nombre), Some(resultado)) =
            (n.child_by_field_name("name"), n.child_by_field_name("result"))
        else {
            return;
        };
        let primero = if resultado.kind() == "parameter_list" {
            children_of(resultado)
                .into_iter()
                .find(|c| c.kind() == "parameter_declaration")
                .and_then(|d| d.child_by_field_name("type"))
        } else {
            Some(resultado)
        };
        let Some(tipo) = primero.and_then(|t| self.tipo(t)) else {
            return;
        };
        let owner = n
            .child_by_field_name("receiver")
            .map(|r| crate::go_extract::receiver_owner(r, self.src))
            .unwrap_or_default();
        self.out.fn_returns.push(FnReturn {
            line: linea(n),
            name: self.texto(nombre).to_owned(),
            owner,
            type_name: receptor::nombre_de(&tipo).to_owned(),
            type_path: tipo,
            ..FnReturn::default()
        });
    }

    fn anotar_tipo(&mut self, n: Node<'a>) {
        let (Some(nombre), Some(tipo)) =
            (n.child_by_field_name("name"), n.child_by_field_name("type"))
        else {
            return;
        };
        let owner = self.texto(nombre).to_owned();
        let mut filas: Vec<(String, &str, String)> = Vec::new();
        if n.kind() == "type_alias" {
            if let Some(t) = self.tipo(tipo) {
                filas.push((String::new(), BASE, t));
            }
        } else if tipo.kind() == "interface_type" {
            filas.push((String::new(), ABIERTO, String::new()));
        } else if tipo.kind() == "struct_type" {
            let campos = children_of(tipo)
                .into_iter()
                .filter(|c| c.kind() == "field_declaration_list")
                .flat_map(children_of)
                .filter(|c| c.kind() == "field_declaration");
            for campo in campos {
                let Some(t) = campo.child_by_field_name("type").and_then(|t| self.tipo(t)) else {
                    continue;
                };
                let nombres: Vec<&str> = children_of(campo)
                    .into_iter()
                    .filter(|c| c.kind() == "field_identifier")
                    .map(|c| self.texto(c))
                    .collect();
                if nombres.is_empty() {
                    filas.push((String::new(), BASE, t.clone()));
                    filas.push((receptor::nombre_de(&t).to_owned(), "", t));
                } else {
                    filas.extend(nombres.into_iter().map(|c| (c.to_owned(), "", t.clone())));
                }
            }
        }
        for (field, variant, t) in filas {
            self.out.decl_fields.push(DeclField {
                owner: owner.clone(),
                variant: variant.to_owned(),
                field,
                type_name: receptor::nombre_de(&t).to_owned(),
                type_path: t,
                ..DeclField::default()
            });
        }
    }

    fn anotar_receptor(&mut self, n: Node<'a>) {
        let (Some(operando), Some(campo)) =
            (n.child_by_field_name("operand"), n.child_by_field_name("field"))
        else {
            return;
        };
        if self.paquete(operando).is_some() {
            return;
        }
        let Some(steps) = self.expresion(operando, HONDO) else {
            return;
        };
        let texto = self.texto(operando);
        self.out.deferred_receivers.push(DeferredReceiver {
            line: linea(n),
            method: self.texto(campo).to_owned(),
            receiver: if texto.len() <= TEXTO_CORTO { texto.to_owned() } else { String::new() },
            steps,
        });
    }
}
