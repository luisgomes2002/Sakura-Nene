//! O que a pessoa digita no formulário.

pub const MAX_TITULO: usize = 100;
pub const MAX_TEXTO: usize = 1500;

#[derive(Debug, PartialEq, Eq)]
pub struct Entrada {
    pub titulo: String,
    pub texto: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ErroEntrada {
    Vazio(&'static str),
    Longo(&'static str, usize),
}

pub fn ler_entrada(titulo: &str, texto: &str) -> Result<Entrada, ErroEntrada> {
    Ok(Entrada {
        titulo: campo("título", titulo, MAX_TITULO)?,
        texto: campo("texto", texto, MAX_TEXTO)?,
    })
}

fn campo(nome: &'static str, valor: &str, maximo: usize) -> Result<String, ErroEntrada> {
    let valor = valor.trim();
    if valor.is_empty() {
        return Err(ErroEntrada::Vazio(nome));
    }
    if valor.chars().count() > maximo {
        return Err(ErroEntrada::Longo(nome, maximo));
    }
    Ok(valor.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limites_100_e_1500_em_caracteres() {
        let (titulo, texto) = ("é".repeat(100), "ã".repeat(1500));
        assert!(ler_entrada(&titulo, &texto).is_ok());
        assert_eq!(
            ler_entrada(&format!("{titulo}é"), &texto),
            Err(ErroEntrada::Longo("título", 100))
        );
        assert_eq!(
            ler_entrada(&titulo, &format!("{texto}ã")),
            Err(ErroEntrada::Longo("texto", 1500))
        );
    }

    #[test]
    fn so_espacos_e_vazio() {
        assert_eq!(ler_entrada("  ", "x"), Err(ErroEntrada::Vazio("título")));
        assert_eq!(ler_entrada("t", " \n "), Err(ErroEntrada::Vazio("texto")));
    }
}
