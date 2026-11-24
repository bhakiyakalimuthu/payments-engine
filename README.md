# Payments Engine

A small Rust CLI that reads transactions from a CSV file, updates client accounts, and writes the final balances as CSV.

## How to Run

```bash
cargo build
cargo run -- transactions.csv > accounts.csv
```

The program accepts exactly one input filename. Account balances go to stdout. Errors and the rejected transaction count go to stderr.

## Testing

A larger sample is included in `tests/data/large.csv`. It contains
4,500 transactions across 1,000 clients, covering deposits, withdrawals,
disputes, resolutions, chargebacks, and rejected withdrawals.

Expected balances are in `tests/data/large_expected.csv`.
The sample produces 250 intentional withdrawal rejections.

To run it:

```bash
cargo run -- tests/data/large.csv > /tmp/payments-large.csv
```

Compare account rows by client ID, since output order is unspecified.

## CSV Format

The input must have these headers in this order:

```csv
type,client,tx,amount
```

Supported transaction types:

- `deposit`
- `withdrawal`
- `dispute`
- `resolve`
- `chargeback`

Spaces around fields are accepted. Deposits and withdrawals require a positive amount with up to four decimal places.

Disputes, resolves, and chargebacks use the amount from the original deposit. Their amount field can be empty or omitted. If a value is provided, it is ignored.

The program uses the `csv` crate's parsing rules. It checks headers, column counts, and field values, but does not add strict quote validation. Some malformed quoting may still be accepted.

The output has these columns:

```csv
client,available,held,total,locked
```

Balances are shown with four decimal places. Client rows can appear in any order.

## Code Structure

- `account.rs` validates amounts and updates balances.
- `engine.rs` manages accounts, transaction history, and dispute states.
- `transaction.rs` defines transaction types and IDs.
- `input.rs` reads CSV rows and processes transactions.
- `output.rs` writes the final account balances.
- `main.rs` handles command-line arguments, files, and exit status.
- `lib.rs` exposes the modules used by the CLI and tests.

## Design Decisions

I used `rust_decimal` to avoid binary floating-point errors when handling money. The arithmetic helpers also compare results against integer units of `0.0001`. This catches precision loss as well as overflow.

Each account operation follows the same order: validate, calculate, then update. If a check fails, the balances stay unchanged. The engine updates transaction history only after the account operation succeeds.

Total is calculated as `available + held` instead of being stored separately. This avoids keeping three balance fields in sync.

The program reads one CSV row at a time and processes rows in file order. Accounts and successful transaction history remain in memory, so memory usage grows with the number of clients and accepted transactions.

Deposit history stores the client, original amount, and dispute state. For withdrawals, it stores only a marker against the transaction ID. This is enough for duplicate checks, but it is not a complete audit history.

## Assumptions

Some behavior was not fully defined, so I made these choices:

- Only successful deposits can be disputed.
- The client ID on a dispute, resolve, or chargeback must match the original deposit's client.
- Dispute operations referencing withdrawals are ignored.
- A dispute holds the full deposit amount, even if the client has already spent the funds. Available funds can become negative.
- A resolved deposit can be disputed again.
- Resolve and chargeback apply to the currently open dispute. Without a separate dispute ID, the engine cannot identify an event replayed from an older dispute.
- A chargeback is final and locks the account. All later balance changes are rejected, including changes to other open disputes.
- Successful deposits and withdrawals reserve their IDs globally across clients. Rejected transactions do not reserve IDs.
- An account is created only after its first successful deposit. Rejected or ignored operations do not create accounts.

## Error Handling

The program rejects the current transaction and continues for normal business failures:

- Insufficient available funds
- A withdrawal from a missing account
- A transaction ID already used by a successful deposit or withdrawal
- An operation that would change a locked account

Dispute events are ignored when the referenced transaction is unknown, belongs to another client, or is not in the required state.

Input errors stop processing. These include invalid headers, unsupported column counts, unknown transaction types, and missing or invalid amounts for deposits and withdrawals.

Arithmetic failures and inconsistent state also stop processing. For example, an active dispute requiring more held funds than the account contains is an internal inconsistency. A recorded deposit without its account is also fatal.

Fatal errors go to stderr and return a nonzero exit code. The account report is written only after input processing succeeds. If writing the report fails, the output may be incomplete.

## Tests

```bash
cargo test
```

The tests cover balance changes, dispute states, duplicate IDs, rejected operations, arithmetic limits, CSV input, and CLI behavior.

Sample inputs and expected outputs are in `tests/data`.

## Production Improvements

The current state is kept in memory and is lost when the process exits. For production, I would persist transactions and balance changes together, with recovery and reconciliation support.

I would also add resource limits. Multiple input streams sharing accounts would need clear ordering and bounded processing.

Withdrawal returns and investigations would need separate rules for each payment network. A returned bank transfer and a completed crypto withdrawal cannot be handled in the same way.
