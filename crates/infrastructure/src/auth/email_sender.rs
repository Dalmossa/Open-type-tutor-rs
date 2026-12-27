//! Envio SMTP (STARTTLS) em thread separada, para não atrasar a resposta.

use std::thread;
use std::time::Duration;

use application::ports::email::{EmailMessage, EmailSender};
use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{Message, SmtpTransport, Transport};

pub struct SmtpEmailSender {
    transport: Option<SmtpTransport>,
    from: String,
}

impl SmtpEmailSender {
    /// Lê SMTP_HOST, SMTP_PORT, SMTP_USER, SMTP_PASS e MAIL_FROM.
    pub fn from_env() -> Self {
        let var = |key: &str| std::env::var(key).unwrap_or_default();
        let host = var("SMTP_HOST");
        let transport = if host.is_empty() {
            None
        } else {
            match SmtpTransport::starttls_relay(&host) {
                Ok(builder) => Some(
                    builder
                        .port(var("SMTP_PORT").parse().unwrap_or(587))
                        .credentials(Credentials::new(var("SMTP_USER"), var("SMTP_PASS")))
                        .timeout(Some(Duration::from_secs(20)))
                        .build(),
                ),
                Err(error) => {
                    tracing::error!("configuração SMTP inválida: {error}");
                    None
                }
            }
        };
        Self {
            transport,
            from: var("MAIL_FROM"),
        }
    }

    fn build(&self, message: &EmailMessage) -> Result<Message, String> {
        let from = format!("OpenType Tutor <{}>", self.from);
        Message::builder()
            .from(from.parse().map_err(|_| "remetente inválido".to_string())?)
            .to(message
                .to
                .parse()
                .map_err(|_| "destinatário inválido".to_string())?)
            .subject(message.subject.as_str())
            .header(ContentType::TEXT_PLAIN)
            .body(message.body.clone())
            .map_err(|error| error.to_string())
    }
}

impl EmailSender for SmtpEmailSender {
    fn send(&self, message: EmailMessage) {
        let Some(transport) = self.transport.clone() else {
            tracing::warn!("SMTP não configurado: e-mail não enviado");
            return;
        };
        match self.build(&message) {
            Ok(email) => {
                thread::spawn(move || deliver(&transport, &email));
            }
            Err(error) => tracing::error!("e-mail não montado: {error}"),
        }
    }
}

fn deliver(transport: &SmtpTransport, email: &Message) {
    for attempt in 1..=3u64 {
        match transport.send(email) {
            Ok(_) => {
                tracing::info!("e-mail enviado");
                return;
            }
            Err(error) if error.is_permanent() || attempt == 3 => {
                tracing::error!("falha definitiva no envio: {error}");
                return;
            }
            Err(error) => {
                tracing::warn!("tentativa {attempt} falhou: {error}");
                thread::sleep(Duration::from_secs(attempt * 2));
            }
        }
    }
}
