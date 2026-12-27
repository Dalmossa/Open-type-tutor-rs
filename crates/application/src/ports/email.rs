//! Port de e-mail transacional.

/// Mensagem de e-mail em texto simples.
#[derive(Debug, Clone)]
pub struct EmailMessage {
    pub to: String,
    pub subject: String,
    pub body: String,
}

pub trait EmailSender: Send + Sync + 'static {
    /// Enfileira o envio e retorna imediatamente.
    fn send(&self, message: EmailMessage);
}
