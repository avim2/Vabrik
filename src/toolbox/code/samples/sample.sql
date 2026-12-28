-- CREATE TABLE fake (id int);
/* create view fake2 as select 1; */
CREATE TABLE IF NOT EXISTS shop.orders ( -- @@ table shop::orders +4
    id SERIAL PRIMARY KEY,
    note TEXT DEFAULT 'create table fake3 (',
    CONSTRAINT fk FOREIGN KEY (id) REFERENCES users (id)
);
create temporary table "Quoted Name" (a int); -- @@ table Quoted Name +0
CREATE UNIQUE INDEX CONCURRENTLY idx_orders ON shop.orders (id); -- @@ index idx_orders +0
CREATE OR REPLACE VIEW `big` AS SELECT * FROM shop.orders WHERE id > 5; -- @@ view big +0
CREATE OR REPLACE FUNCTION add_one(n int) RETURNS int AS $body$ -- @@ function add_one +5
BEGIN
    -- create table fake4 (x int);
    RETURN n + 1;
END;
$body$ LANGUAGE plpgsql;
CREATE TRIGGER touch AFTER UPDATE ON orders FOR EACH ROW BEGIN -- @@ trigger touch +3
    UPDATE orders SET note = 'x';
    SELECT CASE WHEN 1 THEN 2 END;
END;
CREATE TYPE mood AS ENUM ('sad', 'ok'); -- @@ type mood +0
CREATE PROCEDURE [dbo].[Clean Up] @days int AS -- @@ procedure dbo::Clean Up +4
BEGIN
    IF @days > 1 DELETE FROM orders;
    SELECT 1;
END
GO
CREATE SCHEMA shop2; -- @@ schema shop2 +0
INSERT INTO orders VALUES (1, 'create view fake5');
