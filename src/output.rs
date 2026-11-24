use rust_decimal::Decimal;
use std::io::Write;

use crate::engine::Engine;

#[derive(Debug)]
pub enum OutputError {
    Csv(csv::Error),
    Io(std::io::Error),
    BalanceOverflow,
}

pub fn write_accounts<W: Write>(engine: &Engine, destination: W) -> Result<(), OutputError> {
    let mut writer = csv::Writer::from_writer(destination);

    writer
        .write_record(["client", "available", "held", "total", "locked"])
        .map_err(OutputError::Csv)?;

    for (client_id, account) in engine.accounts() {
        let total = account.total().ok_or(OutputError::BalanceOverflow)?;

        writer
            .write_record([
                client_id.0.to_string(),
                format_balance(account.available()),
                format_balance(account.held()),
                format_balance(total),
                account.locked().to_string(),
            ])
            .map_err(OutputError::Csv)?;
    }
    writer.flush().map_err(OutputError::Io)?;
    Ok(())
}

fn format_balance(value: Decimal) -> String {
    let mut text = value.to_string();

    let places = text
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.len());

    if !text.contains('.') {
        text.push('.');
    }

    for _ in places..4 {
        text.push('0');
    }

    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transaction::{ClientId, TransactionId};
    use rust_decimal::Decimal;

    #[test]
    fn writes_balances_with_four_decimal_places() {
        let mut engine = Engine::default();

        engine
            .deposit(ClientId(1), TransactionId(100), Decimal::new(15, 1))
            .unwrap();
        let mut buffer = Vec::new();
        write_accounts(&engine, &mut buffer).unwrap();
        let output = String::from_utf8(buffer).unwrap();

        assert_eq!(
            output,
            "client,available,held,total,locked\n\
             1,1.5000,0.0000,1.5000,false\n",
        );
    }

    #[test]
    fn empty_engine_still_writes_header() {
        let engine = Engine::default();
        let mut buffer = Vec::new();

        write_accounts(&engine, &mut buffer).unwrap();

        assert_eq!(
            String::from_utf8(buffer).unwrap(),
            "client,available,held,total,locked\n",
        );
    }
    struct FailingWriter;

    impl std::io::Write for FailingWriter {
        fn write(&mut self, _buffer: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "simulated write failure",
            ))
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn reports_output_write_failure() {
        let engine = Engine::default();

        let result = write_accounts(&engine, FailingWriter);

        assert!(matches!(
            result,
            Err(OutputError::Csv(_)) | Err(OutputError::Io(_)),
        ));
    }

    #[test]
    fn writes_maximum_balance_without_panicking() {
        let mut engine = Engine::default();

        engine
            .deposit(ClientId(1), TransactionId(100), Decimal::MAX)
            .unwrap();

        let mut buffer = Vec::new();
        write_accounts(&engine, &mut buffer).unwrap();

        assert_eq!(
            String::from_utf8(buffer).unwrap(),
            concat!(
                "client,available,held,total,locked\n",
                "1,79228162514264337593543950335.0000,",
                "0.0000,79228162514264337593543950335.0000,false\n",
            ),
        );
    }
}
