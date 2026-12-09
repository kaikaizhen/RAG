-- 讓 Claude 透過這裡的 MCP 讀寫 Workspace 筆記（存在問答後端、跟著 Space）。
-- 使用者在網站上明確允許時，瀏覽器向問答後端建立一把只能讀筆記、寫 Draft 的應用程式權杖，交給這裡加密保存。
-- 存權杖編號是為了取消時能在問答後端撤銷同一把。
ALTER TABLE users ADD COLUMN rag_api_token_enc text;
ALTER TABLE users ADD COLUMN rag_api_token_id integer;
