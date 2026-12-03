-- A company's listed competitors, shown as ticker pills on its company page.
-- They are not copied onto the company's pins as related and supplier ones are.
ALTER TABLE "CompanyRelation" DROP CONSTRAINT "CK_CompanyRelation_relation";
ALTER TABLE "CompanyRelation" ADD CONSTRAINT "CK_CompanyRelation_relation" CHECK ("relation" IN ('related', 'supplier', 'competitor'));
