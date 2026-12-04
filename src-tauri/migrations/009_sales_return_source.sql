ALTER TABLE transaction_items
    ADD COLUMN return_source_item_id INTEGER REFERENCES transaction_items(id);
