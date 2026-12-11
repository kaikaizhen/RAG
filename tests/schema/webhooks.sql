CREATE TABLE IF NOT EXISTS `Webhook` (
  `ID`                  int(11)      NOT NULL AUTO_INCREMENT,
  `UserID`              int(11)      NOT NULL,
  `Name`                varchar(50)  CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NOT NULL,
  `Url`                 varchar(500) NOT NULL,
  `SecretProtected`     varchar(200) NOT NULL,
  `Events`              varchar(200) NOT NULL,
  `IsActive`            tinyint(1)   NOT NULL DEFAULT 1,
  `ConsecutiveFailures` int(11)      NOT NULL DEFAULT 0,
  `DisabledReason`      varchar(200) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NULL,
  `CreateAt`            datetime     NOT NULL,
  PRIMARY KEY (`ID`),
  KEY `ix_webhook_user` (`UserID`),
  CONSTRAINT `fk_webhook_user` FOREIGN KEY (`UserID`) REFERENCES `UserCache` (`ID`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS `WebhookDelivery` (
  `ID`            int(11)      NOT NULL AUTO_INCREMENT,
  `WebhookID`     int(11)      NOT NULL,
  `EventID`       varchar(36)  NOT NULL,
  `Event`         varchar(40)  NOT NULL,
  `Payload`       text         CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NOT NULL,
  `Status`        varchar(20)  NOT NULL DEFAULT 'Pending',
  `Attempts`      int(11)      NOT NULL DEFAULT 0,
  `NextAttemptAt` datetime     NULL,
  `LastStatusCode` int(11)     NULL,
  `LastError`     varchar(300) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NULL,
  `CreateAt`      datetime     NOT NULL,
  `DeliveredAt`   datetime     NULL,
  PRIMARY KEY (`ID`),
  KEY `ix_delivery_due` (`Status`, `NextAttemptAt`),
  KEY `ix_delivery_webhook` (`WebhookID`, `CreateAt`),
  CONSTRAINT `fk_delivery_webhook` FOREIGN KEY (`WebhookID`) REFERENCES `Webhook` (`ID`) ON DELETE CASCADE,
  CONSTRAINT `ck_delivery_status` CHECK (`Status` IN ('Pending','Succeeded','Dead'))
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
